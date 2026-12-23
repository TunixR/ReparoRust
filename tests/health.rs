use laravel::testing::prelude::*;

#[laravel::test]
async fn the_health_check_answers_once_the_app_has_booted(app: Application) {
    app.get("/up").await.assert_ok();
}
