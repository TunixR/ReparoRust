use super::check;

const REPEATED: &str = "<standardLoopCharacteristics/>";
const ONE_BY_ONE: &str = r#"<multiInstanceLoopCharacteristics isSequential="true"/>"#;
const ALL_AT_ONCE: &str = "<multiInstanceLoopCharacteristics/>";

fn bpmn(process: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL">
          <bpmn:process id="approvals">{}</bpmn:process>
        </bpmn:definitions>"#,
        process
            .replace("</", "</bpmn:")
            .replace('<', "<bpmn:")
            .replace("<bpmn:/bpmn:", "</bpmn:")
    )
}

fn flows(flows: &str) -> String {
    flows
        .split_whitespace()
        .map(|flow| {
            let (source, target) = flow.split_once('>').expect("a flow is source>target");
            format!(r#"<sequenceFlow sourceRef="{source}" targetRef="{target}"/>"#)
        })
        .collect()
}

fn requests_of_each_approver() -> String {
    let nodes = r#"
        <startEvent id="start"/>
        <task id="log_in"/>
        <exclusiveGateway id="each_approver" name="For each approver"/>
        <task id="open_approver"/>
        <exclusiveGateway id="each_request" name="For each request"/>
        <userTask id="approve" name="Click Approve"/>
        <userTask id="reject"/>
        <exclusiveGateway id="next_request"/>
        <exclusiveGateway id="next_approver"/>
        <task id="log_out"/>"#;
    let flows = flows(
        "start>log_in log_in>each_approver each_approver>open_approver \
         open_approver>each_request each_request>approve each_request>reject \
         approve>next_request reject>next_request next_request>each_request \
         next_request>next_approver next_approver>each_approver next_approver>log_out",
    );
    bpmn(&format!("{nodes}{flows}"))
}

fn requests_in_a_subprocess(looping: &str) -> String {
    let inner = flows("begin>open open>check check>open check>approve");
    let outer = flows("start>each_request each_request>log_out");
    bpmn(&format!(
        r#"<startEvent id="start"/>
        <subProcess id="each_request" name="For each request">
          {looping}
          <startEvent id="begin"/>
          <task id="open"/><exclusiveGateway id="check"/><task id="approve"/>{inner}
        </subProcess>
        <task id="log_out"/>{outer}"#
    ))
}

#[test]
fn a_task_needs_one_pass_for_each_loop_around_it() {
    let nested = requests_of_each_approver();
    let repeated = requests_in_a_subprocess(REPEATED);
    let one_by_one = requests_in_a_subprocess(ONE_BY_ONE);
    let once = requests_in_a_subprocess("");
    let repeated_in_a_cycle = bpmn(&format!(
        r#"<startEvent id="start"/><exclusiveGateway id="each_approver"/>
        <subProcess id="each_request">{REPEATED}<task id="approve"/></subProcess>
        <endEvent id="end"/>{}"#,
        flows(
            "start>each_approver each_approver>each_request each_request>each_approver each_approver>end"
        )
    ));
    let accepted: [(&str, &str, &[i64], &str); 8] = [
        (&nested, "log_in", &[], "log_in, in no loop"),
        (&nested, "log_out", &[], "log_out, in no loop"),
        (
            &nested,
            "open_approver",
            &[1],
            "open_approver, in pass 1 of each_approver (For each approver)",
        ),
        (
            &nested,
            "approve",
            &[1, 0],
            "approve (Click Approve), in pass 1 of each_approver (For each approver), \
             pass 0 of each_request (For each request)",
        ),
        (
            &repeated,
            "approve",
            &[3],
            "approve, in pass 3 of each_request (For each request)",
        ),
        (
            &one_by_one,
            "open",
            &[3, 1],
            "open, in pass 3 of each_request (For each request), pass 1 of open",
        ),
        (&once, "approve", &[], "approve, in no loop"),
        (
            &repeated_in_a_cycle,
            "approve",
            &[1, 3],
            "approve, in pass 1 of each_approver, pass 3 of each_request",
        ),
    ];

    for (model, task_id, passes, place) in accepted {
        assert_eq!(check(model, task_id, passes), Ok(place.to_owned()));
    }
}

#[test]
fn wrong_passes_are_refused_with_the_loops_they_are_for() {
    let nested = requests_of_each_approver();
    let refused: [(&str, &[i64], &str); 4] = [
        (
            "approve",
            &[1],
            "approve (Click Approve) needs one pass in loop_iteration for each loop \
             around it, outermost first: each_approver (For each approver), each_request (For each request). It has 1",
        ),
        (
            "open_approver",
            &[],
            "open_approver needs one pass in loop_iteration for each loop around it, outermost \
             first: each_approver (For each approver). It has 0",
        ),
        (
            "log_in",
            &[0],
            "log_in is in no loop, so loop_iteration must be []",
        ),
        (
            "open_approver",
            &[-1],
            "loop_iteration has -1, but the first pass of a loop is 0",
        ),
    ];

    for (task_id, passes, reason) in refused {
        assert_eq!(check(&nested, task_id, passes), Err(reason.to_owned()));
    }
}

#[test]
fn passes_are_taken_as_given_where_the_loops_cant_be_read() {
    let all_at_once = requests_in_a_subprocess(ALL_AT_ONCE);
    let repeated_task = bpmn(&format!(r#"<task id="approve">{REPEATED}</task>"#));
    let two_ways_in = bpmn(&format!(
        r#"<startEvent id="start"/><task id="approve"/><task id="reject"/>{}"#,
        flows("start>approve start>reject approve>reject reject>approve")
    ));
    let no_way_in = bpmn(&format!(
        r#"<startEvent id="start"/><task id="approve"/><task id="reject"/>{}"#,
        flows("approve>reject reject>approve")
    ));
    let outline = "process approvals\n  for each_request\n    approve \"Click Approve\"";

    for model in [
        &all_at_once,
        &repeated_task,
        &two_ways_in,
        &no_way_in,
        outline,
    ] {
        let place = check(model, "approve", &[4]);

        let taken = "approve, with loop_iteration as given: [4]. \
                     The loops around the Task can't be read from this Process model";
        assert_eq!(place, Ok(taken.to_owned()), "{model}");
    }
}

#[test]
fn an_id_that_names_no_task_is_refused_with_the_valid_ones() {
    let approvals = bpmn(
        r#"<startEvent id="start"/><callActivity id="log_in"/><task id="approve" name="Click Approve"/>"#,
    );
    let many: String = (1..=52).map(|n| format!(r#"<task id="t{n}"/>"#)).collect();
    let first_50: Vec<_> = (1..=50).map(|n| format!("t{n}")).collect();
    let refused = [
        (
            approvals.as_str(),
            "start",
            "`start` is not a Task of the Process model; \
             valid Tasks: log_in, approve (Click Approve)"
                .to_owned(),
        ),
        (
            &bpmn(&many),
            "t53",
            format!(
                "`t53` is not a Task of the Process model; valid Tasks: {}, and 2 more",
                first_50.join(", ")
            ),
        ),
        (
            &bpmn(""),
            "approve",
            "`approve` is not a Task of the Process model; the model has no Tasks".to_owned(),
        ),
        (
            "log_in, then approve",
            "aprove",
            "`aprove` does not appear in the Process model: write the id of a Task exactly as the \
             model does, never the event_id of an Event"
                .to_owned(),
        ),
    ];

    for (model, task_id, reason) in refused {
        assert_eq!(check(model, task_id, &[]), Err(reason));
    }
}

#[test]
fn a_blank_id_is_refused_whatever_the_model() {
    let needed = "continue_from_task_id is needed unless the Process is finished";
    let approve = bpmn(r#"<task id="approve"/>"#);
    let refused = [
        (approve.as_str(), format!("{needed}; valid Tasks: approve")),
        ("log in, then approve", needed.to_owned()),
    ];

    for (model, reason) in refused {
        assert_eq!(check(model, " ", &[]), Err(reason));
    }
}

#[test]
fn a_model_with_a_document_type_is_read_as_text_and_its_entities_stay_closed() {
    let model = r#"<!DOCTYPE definitions [<!ENTITY hidden "approve">]>
        <definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL">
          <process id="approvals"><task id="log_in"/><task id="&hidden;_all"/></process>
        </definitions>"#;

    let as_text = check(model, "log_in", &[1]).expect("the id is in the text");

    assert!(as_text.contains("as given"), "{as_text}");
    assert!(check(model, "approve_all", &[]).is_err());
}

#[test]
fn subprocesses_nested_very_deep_are_read() {
    let depth = 50_000;
    let model = bpmn(&format!(
        r#"{}<task id="approve"/>{}"#,
        r#"<subProcess id="deeper">"#.repeat(depth),
        "</subProcess>".repeat(depth)
    ));

    assert_eq!(
        check(&model, "approve", &[]),
        Ok("approve, in no loop".to_owned())
    );
}
