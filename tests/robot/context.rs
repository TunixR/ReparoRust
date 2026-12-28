use laravel::context::Context;
use laravel::testing::prelude::*;
use serde_json::json;
use strands::hooks::AfterToolCallEvent;
use strands::testing::{MockModel, MockTurn};
use strands::tools::FunctionTool;

use crate::support;

#[laravel::test]
async fn a_tool_and_its_hook_write_rows_in_laravels_context(
    _app: Application,
) -> laravel::Result<()> {
    let in_tool = Context::current().expect("a test runs in Laravel's context");
    let in_hook = in_tool.clone();
    let tool = FunctionTool::builder("write", "Writes a row")
        .input_schema(json!({"type": "object", "properties": {}}))
        .callback(move |_, _| {
            let write = in_tool
                .clone()
                .scope(support::make_graph("tool", false, false));
            async move {
                write.await;
                Ok("written".to_owned().into())
            }
        });
    let model = MockModel::from_turns([
        support::call("write", "write-1", json!({})),
        MockTurn::text("Written."),
    ]);
    let mut agent = strands::Agent::builder()
        .model(model)
        .tools([tool])
        .printer(false)
        .build()?;
    agent.add_async_hook::<AfterToolCallEvent>(move |_: &mut AfterToolCallEvent| {
        let write = in_hook
            .clone()
            .scope(support::make_graph("hook", false, false));
        Box::pin(async move {
            write.await;
            Ok::<(), strands::Error>(())
        })
    });

    agent.invoke("Write a row.").await?;

    let names = laravel::db::query!("SELECT jsonb_agg(name ORDER BY name) FROM graphs")
        .scalar::<serde_json::Value>()
        .await?;
    assert_eq!(names, Some(json!(["hook", "tool"])));
    Ok(())
}
