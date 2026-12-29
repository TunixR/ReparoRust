mod bpmn;
mod cycles;

const MOST_LISTED_TASKS: usize = 50;
type Parser = fn(&str) -> Option<Vec<Task>>;

const PARSERS: [Parser; 1] = [bpmn::tasks];

struct Task {
    element: Element,
    loops: Option<Vec<Element>>,
}

#[derive(Clone)]
struct Element {
    id: String,
    name: Option<String>,
}

impl Element {
    fn described(&self) -> String {
        match &self.name {
            Some(name) => format!("{} ({name})", self.id),
            None => self.id.clone(),
        }
    }
}

pub fn check(model: &str, task_id: &str, passes: &[i64]) -> Result<String, String> {
    if let Some(pass) = passes.iter().find(|pass| **pass < 0) {
        return Err(format!(
            "loop_iteration has {pass}, but the first pass of a loop is 0"
        ));
    }
    let tasks = PARSERS.iter().find_map(|tasks_of| tasks_of(model));
    if task_id.trim().is_empty() {
        let needed = "continue_from_task_id is needed unless the Process is finished";
        return Err(tasks.map_or_else(
            || needed.to_owned(),
            |tasks| format!("{needed}; {}", listed(&tasks)),
        ));
    }
    match tasks {
        Some(tasks) => check_among(&tasks, task_id, passes),
        None if model.contains(task_id) => Ok(as_given(task_id, passes)),
        None => Err(format!(
            "`{task_id}` does not appear in the Process model: write the id of a Task exactly as \
             the model does, never the event_id of an Event"
        )),
    }
}

fn check_among(tasks: &[Task], task_id: &str, passes: &[i64]) -> Result<String, String> {
    let Some(task) = tasks.iter().find(|task| task.element.id == task_id) else {
        let valid = listed(tasks);
        return Err(format!(
            "`{task_id}` is not a Task of the Process model; {valid}"
        ));
    };
    let described = task.element.described();
    let Some(loops) = &task.loops else {
        return Ok(as_given(&described, passes));
    };
    if loops.len() != passes.len() {
        return Err(wrong_passes(&described, loops, passes.len()));
    }
    let place: Vec<_> = loops
        .iter()
        .zip(passes)
        .map(|(around, pass)| format!("pass {pass} of {}", around.described()))
        .collect();
    Ok(match place.as_slice() {
        [] => format!("{described}, in no loop"),
        place => format!("{described}, in {}", place.join(", ")),
    })
}

fn as_given(task: &str, passes: &[i64]) -> String {
    format!(
        "{task}, with loop_iteration as given: {passes:?}. The loops around the Task can't be read \
         from this Process model"
    )
}

fn wrong_passes(task: &str, loops: &[Element], given: usize) -> String {
    if loops.is_empty() {
        return format!("{task} is in no loop, so loop_iteration must be []");
    }
    let around: Vec<_> = loops.iter().map(Element::described).collect();
    format!(
        "{task} needs one pass in loop_iteration for each loop around it, outermost first: {}. \
         It has {given}",
        around.join(", ")
    )
}

fn listed(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return "the model has no Tasks".into();
    }
    let listed: Vec<_> = tasks
        .iter()
        .take(MOST_LISTED_TASKS)
        .map(|task| task.element.described())
        .collect();
    let listed = listed.join(", ");
    match tasks.len().saturating_sub(MOST_LISTED_TASKS) {
        0 => format!("valid Tasks: {listed}"),
        unlisted => format!("valid Tasks: {listed}, and {unlisted} more"),
    }
}

#[cfg(test)]
mod tests;
