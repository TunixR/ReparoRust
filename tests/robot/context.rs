use std::sync::Arc;

use app::testing::{InLaravel, robot_handle};
use laravel::testing::prelude::*;
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::tools::FunctionTool;

use crate::support;

#[laravel::test]
async fn a_tool_writes_rows_in_laravels_context(_app: Application) -> laravel::Result<()> {
    let tool = FunctionTool::builder("write", "Writes a row")
        .input_schema(json!({"type": "object", "properties": {}}))
        .callback(|_, _| async {
            support::make_graph("tool", false, false).await;
            Ok("written".to_owned().into())
        });
    let model = MockModel::from_turns([
        support::call("write", "write-1", json!({})),
        MockTurn::text("Written."),
    ]);
    let mut agent = strands::Agent::builder()
        .model(model)
        .tools([InLaravel::new(Arc::new(tool), robot_handle().0)])
        .printer(false)
        .build()?;

    agent.invoke("Write a row.").await?;

    let names = laravel::db::query!("SELECT jsonb_agg(name) FROM graphs")
        .scalar::<serde_json::Value>()
        .await?;
    assert_eq!(names, Some(json!(["tool"])));
    Ok(())
}
