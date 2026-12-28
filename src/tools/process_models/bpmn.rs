use roxmltree::{Document, Node};

use super::cycles::Flow;
use super::{Element, Task};

const NAMESPACE: &str = "http://www.omg.org/spec/BPMN/20100524/MODEL";
const TASKS: [&str; 9] = [
    "task",
    "userTask",
    "serviceTask",
    "manualTask",
    "scriptTask",
    "sendTask",
    "receiveTask",
    "businessRuleTask",
    "callActivity",
];
const SUBPROCESSES: [&str; 3] = ["subProcess", "transaction", "adHocSubProcess"];

type Loops = Option<Vec<Element>>;

struct Scope<'a, 'input> {
    node: Node<'a, 'input>,
    loops_around: Loops,
}

#[derive(PartialEq)]
enum Repeats {
    Never,
    InOrder,
    AllAtOnce,
}

pub fn tasks(model: &str) -> Option<Vec<Task>> {
    let document = Document::parse(model.trim()).ok()?;
    let root = document.root_element();
    if root.tag_name().namespace() != Some(NAMESPACE) {
        return None;
    }
    let mut scopes: Vec<_> = root
        .descendants()
        .filter(|node| tag(*node) == Some("process"))
        .map(|node| Scope {
            node,
            loops_around: Some(Vec::new()),
        })
        .collect();
    let mut tasks = Vec::new();
    while let Some(scope) = scopes.pop() {
        read(&scope, &mut tasks, &mut scopes);
    }
    tasks.sort_by_key(|(position, _)| *position);
    Some(tasks.into_iter().map(|(_, task)| task).collect())
}

fn read<'a, 'input>(
    scope: &Scope<'a, 'input>,
    tasks: &mut Vec<(usize, Task)>,
    scopes: &mut Vec<Scope<'a, 'input>>,
) {
    let cycles = flow(scope.node).cycles();
    let element_of = |id: &str| {
        scope
            .node
            .children()
            .find(|node| node.attribute("id") == Some(id))
            .and_then(element)
    };
    for node in scope.node.children() {
        let Some(element) = element(node) else {
            continue;
        };
        let loops = scope
            .loops_around
            .as_ref()
            .zip(cycles.as_ref())
            .map(|(around, cycles)| {
                let own = cycles
                    .iter()
                    .filter(|cycle| cycle.body.contains(element.id.as_str()))
                    .filter_map(|cycle| element_of(cycle.header));
                around.iter().cloned().chain(own).collect::<Vec<_>>()
            });
        if is_one_of(node, &TASKS) {
            let loops = loops.filter(|_| repeats(node) == Repeats::Never);
            tasks.push((node.id().get_usize(), Task { element, loops }));
        } else if is_one_of(node, &SUBPROCESSES) {
            scopes.push(Scope {
                node,
                loops_around: inside(node, element, loops),
            });
        }
    }
}

fn inside(subprocess: Node, element: Element, loops: Loops) -> Loops {
    match repeats(subprocess) {
        Repeats::Never => loops,
        Repeats::InOrder => loops.map(|mut loops| {
            loops.push(element);
            loops
        }),
        Repeats::AllAtOnce => None,
    }
}

fn repeats(activity: Node) -> Repeats {
    activity
        .children()
        .find_map(|child| match tag(child)? {
            "standardLoopCharacteristics" => Some(Repeats::InOrder),
            "multiInstanceLoopCharacteristics" => match child.attribute("isSequential") {
                Some("true" | "1") => Some(Repeats::InOrder),
                _ => Some(Repeats::AllAtOnce),
            },
            _ => None,
        })
        .unwrap_or(Repeats::Never)
}

fn flow<'a>(scope: Node<'a, '_>) -> Flow<'a> {
    let mut flow = Flow::default();
    for child in scope.children() {
        if tag(child) == Some("sequenceFlow") {
            let ends = child
                .attribute("sourceRef")
                .zip(child.attribute("targetRef"));
            if let Some((source, target)) = ends {
                flow.connect(source, target);
            }
        } else if let Some(id) = child.attribute("id") {
            flow.add(id);
            if let Some(activity) = child.attribute("attachedToRef") {
                flow.connect(activity, id);
            }
        }
    }
    flow
}

fn tag<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    let name = node.tag_name();
    (name.namespace() == Some(NAMESPACE)).then(|| name.name())
}

fn is_one_of(node: Node, tags: &[&str]) -> bool {
    tag(node).is_some_and(|tag| tags.contains(&tag))
}

fn element(node: Node) -> Option<Element> {
    Some(Element {
        id: node.attribute("id")?.to_owned(),
        name: node.attribute("name").map(ToOwned::to_owned),
    })
}
