use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use laravel::http::client;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{crypt, db};
use serde_json::{Value, json};

use crate::support;

const KEY: &str = "sk-proj-0123456789";
const WITH_IMAGES: [(&str, &str); 2] = [("takes_images", "on"), ("max_images", "5")];

async fn sign_in_administrator(app: &Application) -> TestResponse {
    support::add_administrator(app, "ada").await;
    support::sign_in(app, "ada", support::PASSWORD).await
}

#[derive(Default)]
struct Logs(Mutex<Vec<u8>>);

impl Write for &Logs {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(line)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

type Form = Vec<(&'static str, &'static str)>;

fn with(base: Form, changes: &[(&'static str, &'static str)]) -> Form {
    let changed = |field| changes.iter().any(|&(changed, _)| changed == field);
    let unchanged = base.into_iter().filter(|&(field, _)| !changed(field));
    unchanged.chain(changes.iter().copied()).collect()
}

fn vllm(changes: &[(&'static str, &'static str)]) -> Form {
    let base = vec![
        ("name", "holo3"),
        ("provider", "vllm"),
        ("address", "http://localhost:8001/v1"),
    ];
    with(base, changes)
}

fn openai(changes: &[(&'static str, &'static str)]) -> Form {
    let base = vec![
        ("name", "gpt-5.5"),
        ("provider", "openai"),
        ("takes_images", "on"),
        ("max_images", "20"),
        ("input_price", "1.25"),
        ("output_price", "10"),
    ];
    with(base, changes)
}

type Refused = Vec<(Form, &'static [&'static str])>;

fn refused_prices() -> Refused {
    let priced = |input, output| vllm(&[("input_price", input), ("output_price", output)]);
    vec![
        (priced("1.25", ""), &["output_price"]),
        (priced("", "10"), &["input_price"]),
        (priced("1.25", "-1"), &["output_price"]),
        (priced("-1", "10"), &["input_price"]),
        (priced("1000000", "10"), &["input_price"]),
        (
            openai(&[("provider", "openrouter"), ("api_key", KEY)]),
            &["input_price", "output_price"],
        ),
    ]
}

fn refused_connections() -> Refused {
    let compatible = [("provider", "openai_compatible"), ("address", "")];
    vec![
        (vllm(&[("name", "")]), &["name"]),
        (openai(&[]), &["api_key"]),
        (vllm(&[("provider", "openrouter")]), &["api_key"]),
        (vllm(&[("address", "")]), &["address"]),
        (vllm(&compatible), &["address"]),
        (vllm(&[("address", "localhost:8001")]), &["address"]),
        (vllm(&[("address", "https://sk-key@host/v1")]), &["address"]),
        (vllm(&[("address", "https:sk-key@host/v1")]), &["address"]),
    ]
}

fn refused_images() -> Refused {
    vec![
        (vllm(&[("takes_images", "on")]), &["max_images"]),
        (
            vllm(&[("takes_images", "on"), ("max_images", "0")]),
            &["max_images"],
        ),
        (
            openai(&[("max_images", ""), ("output_price", "")]),
            &["api_key", "max_images", "output_price"],
        ),
    ]
}

async fn add(app: &Application, browser: &TestResponse, form: Form) -> laravel::Result<String> {
    app.post("/models")
        .with_cookies_from(browser)
        .form(form)
        .await
        .assert_redirect_to("/models");
    let id: Option<String> = db::query!("SELECT id::text FROM models").scalar().await?;
    Ok(format!("/models/{}", id.expect("the Model is stored")))
}

async fn use_in_an_agent(needs_images: bool) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO agents (id, name, description, prompt, inputs, needs_images, model_id) \
         SELECT uuidv7(), 'Cartographer', 'Reads the UI', 'Read', '{{}}', {needs_images}, id FROM models"
    )
    .insert()
    .await?;
    Ok(())
}

async fn stored() -> laravel::Result<Value> {
    let model: Option<Value> = db::query!("SELECT to_jsonb(models) FROM models")
        .scalar()
        .await?;
    Ok(model.expect("the Model is stored"))
}

async fn stored_key() -> laravel::Result<Option<String>> {
    let encrypted = stored().await?["api_key"]
        .as_str()
        .map(crypt::decrypt_string);
    encrypted.transpose()
}

async fn list(app: &Application, browser: &TestResponse) -> TestResponse {
    let page = app.get("/models").with_cookies_from(browser).await;
    page.assert_ok()
        .assert_dont_see(KEY)
        .assert_inertia()
        .component("Models");
    page
}

#[laravel::test]
async fn an_added_model_is_listed_to_every_user_without_its_api_key(
    app: Application,
) -> laravel::Result<()> {
    let administrator = sign_in_administrator(&app).await;
    let user = support::sign_in_user(&app, "grace").await?;

    app.post("/models")
        .with_cookies_from(&administrator)
        .form([
            ("name", "gpt-5.5"),
            ("provider", "openai"),
            ("address", ""),
            ("api_key", KEY),
            ("takes_images", "on"),
            ("max_images", "20"),
            ("coordinate_space", "normalized_1000"),
            ("observation_tags", "on"),
            ("input_price", "1.25"),
            ("output_price", "10"),
        ])
        .await
        .assert_redirect_to("/models");

    for browser in [&administrator, &user] {
        list(&app, browser)
            .await
            .assert_inertia()
            .has_count("models", 1)
            .first("models", |model| {
                model
                    .equals("name", "gpt-5.5")
                    .equals("provider", "openai")
                    .equals("address", "https://api.openai.com/v1")
                    .equals("takes_images", true)
                    .equals("max_images", 20)
                    .equals("coordinate_space", "normalized_1000")
                    .equals("observation_tags", true)
                    .equals("price.input", "1.250000")
                    .equals("price.output", "10.000000")
                    .missing("api_key")
                    .etc()
            });
    }
    Ok(())
}

#[laravel::test]
async fn a_model_the_backend_cannot_use_is_not_added(app: Application) {
    let browser = sign_in_administrator(&app).await;

    let refused = [refused_connections(), refused_images(), refused_prices()];
    for (form, broken) in refused.concat() {
        app.post("/models")
            .from("/models")
            .with_cookies_from(&browser)
            .form(form)
            .await
            .assert_redirect_back_with_errors(broken);
    }

    app.assert_database_empty("models").await;
}

#[laravel::test]
async fn a_text_only_model_on_a_self_hosted_server_needs_no_key_and_no_image_limit(
    app: Application,
) {
    let browser = sign_in_administrator(&app).await;

    for provider in ["vllm", "openai_compatible"] {
        let free = [
            ("name", provider),
            ("provider", provider),
            ("input_price", "0"),
            ("output_price", "0"),
        ];
        app.post("/models")
            .with_cookies_from(&browser)
            .form(vllm(&free))
            .await
            .assert_redirect_to("/models");
    }

    list(&app, &browser)
        .await
        .assert_inertia()
        .has_count("models", 2)
        .equals("models.0.name", "openai_compatible")
        .equals("models.1.name", "vllm")
        .equals("models.1.max_images", json!(null))
        .equals("models.1.price.output", "0.000000");
}

#[laravel::test]
async fn a_changed_model_shows_its_new_price_and_keeps_its_new_key_encrypted(
    app: Application,
) -> laravel::Result<()> {
    const NEW_KEY: &str = "sk-proj-9876543210";
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, openai(&[("api_key", KEY)])).await?;

    app.put(&model)
        .with_cookies_from(&browser)
        .form(openai(&[("api_key", NEW_KEY), ("output_price", "12.5")]))
        .await
        .assert_redirect_to("/models");

    let page = list(&app, &browser).await;
    page.assert_dont_see(NEW_KEY)
        .assert_inertia()
        .has_count("models", 1)
        .equals("models.0.price.output", "12.500000");
    assert_eq!(stored_key().await?.as_deref(), Some(NEW_KEY));
    assert!(!stored().await?.to_string().contains(NEW_KEY));
    Ok(())
}

#[laravel::test]
async fn a_change_that_leaves_the_key_out_keeps_it_and_one_that_empties_it_removes_it(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, openai(&[("api_key", KEY)])).await?;
    let change = async |form| {
        app.put(&model)
            .from("/models")
            .with_cookies_from(&browser)
            .form(form)
            .await
    };

    change(openai(&[])).await.assert_redirect_to("/models");
    assert_eq!(stored_key().await?.as_deref(), Some(KEY));

    change(openai(&[("api_key", "")]))
        .await
        .assert_redirect_back_with_errors(&["api_key"]);
    assert_eq!(stored_key().await?.as_deref(), Some(KEY));

    change(vllm(&[("api_key", "")]))
        .await
        .assert_redirect_to("/models");
    assert_eq!(stored_key().await?, None);
    Ok(())
}

#[laravel::test]
async fn a_change_to_a_refused_price_leaves_the_model_as_it_was(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, vllm(&[])).await?;
    let before = stored().await?;

    for (form, broken) in refused_prices() {
        app.put(&model)
            .from("/models")
            .with_cookies_from(&browser)
            .form(form)
            .await
            .assert_redirect_back_with_errors(broken);
        assert_eq!(stored().await?, before);
    }
    Ok(())
}

#[laravel::test]
async fn a_refused_form_is_sent_back_without_its_api_key(app: Application) {
    let browser = sign_in_administrator(&app).await;

    app.post("/models")
        .from("/models")
        .with_cookies_from(&browser)
        .form(openai(&[("api_key", KEY), ("max_images", "")]))
        .await
        .assert_redirect_back_with_errors(&["max_images"])
        .assert_session_missing_input("api_key");
}

#[laravel::test]
async fn a_model_that_fails_to_be_stored_is_logged_without_its_api_key(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    db::query!("CREATE TEMPORARY TABLE models () ON COMMIT DROP")
        .statement()
        .await?;
    let logs = Arc::new(Logs::default());
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(Arc::clone(&logs))
        .finish();
    let _logging = tracing::subscriber::set_default(subscriber);

    app.post("/models")
        .with_cookies_from(&browser)
        .form(openai(&[("api_key", KEY)]))
        .await
        .assert_internal_server_error()
        .assert_dont_see(KEY);

    let logs = String::from_utf8(logs.0.lock().unwrap().clone()).expect("text");
    assert!(logs.contains("insert into \"models\""), "{logs}");
    assert!(!logs.contains(KEY), "{logs}");
    Ok(())
}

#[laravel::test]
async fn a_changed_address_needs_the_api_key_again(app: Application) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, openai(&[("api_key", KEY)])).await?;
    let before = stored().await?;

    app.put(&model)
        .from("/models")
        .with_cookies_from(&browser)
        .form(vllm(&[]))
        .await
        .assert_redirect_back_with_errors(&["api_key"]);

    assert_eq!(stored().await?, before);
    Ok(())
}

#[laravel::test]
async fn a_model_keeps_taking_images_while_one_of_its_agents_needs_them(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, vllm(&WITH_IMAGES)).await?;
    use_in_an_agent(true).await?;
    let before = stored().await?;

    app.put(&model)
        .from("/models")
        .with_cookies_from(&browser)
        .form(vllm(&[]))
        .await
        .assert_redirect_back()
        .assert_invalid_messages(&[(
            "takes_images",
            "Agents that need images use this Model: Cartographer.",
        )]);

    assert_eq!(stored().await?, before);
    Ok(())
}

#[laravel::test]
async fn a_model_whose_agents_need_no_images_can_stop_taking_them(
    app: Application,
) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, vllm(&WITH_IMAGES)).await?;
    use_in_an_agent(false).await?;

    app.put(&model)
        .with_cookies_from(&browser)
        .form(vllm(&[]))
        .await
        .assert_redirect_to("/models");

    list(&app, &browser)
        .await
        .assert_inertia()
        .equals("models.0.takes_images", false);
    Ok(())
}

#[laravel::test]
async fn a_model_no_agent_uses_can_be_deleted(app: Application) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, vllm(&[])).await?;

    app.delete(&model)
        .with_cookies_from(&browser)
        .await
        .assert_redirect_to("/models");

    list(&app, &browser)
        .await
        .assert_inertia()
        .has_count("models", 0);
    Ok(())
}

#[laravel::test]
async fn a_model_an_agent_uses_is_not_deleted(app: Application) -> laravel::Result<()> {
    let browser = sign_in_administrator(&app).await;
    let model = add(&app, &browser, vllm(&[])).await?;
    use_in_an_agent(false).await?;
    let before = stored().await?;

    app.delete(&model)
        .from("/models")
        .with_cookies_from(&browser)
        .await
        .assert_redirect_back()
        .assert_invalid_messages(&[("model", "Agents use this Model: Cartographer.")]);

    assert_eq!(stored().await?, before);
    app.assert_database_has("agents", json!({"name": "Cartographer"}))
        .await;
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_adds_changes_or_deletes_a_model(
    app: Application,
) -> laravel::Result<()> {
    let administrator = sign_in_administrator(&app).await;
    let model = add(&app, &administrator, vllm(&[])).await?;
    let before = stored().await?;
    let user = support::sign_in_user(&app, "grace").await?;

    for request in [
        app.post("/models").form(vllm(&[("name", "other")])),
        app.post("/models").form(vllm(&[("name", "")])),
        app.put(&model).form(vllm(&[("name", "other")])),
        app.delete(&model),
    ] {
        request.with_cookies_from(&user).await.assert_forbidden();
    }

    app.assert_database_count("models", 1).await;
    assert_eq!(stored().await?, before);
    Ok(())
}

#[laravel::test]
async fn an_openrouter_model_is_listed_at_its_published_price(
    app: Application,
) -> laravel::Result<()> {
    let _http = client::fake()
        .with(
            "https://openrouter.ai/api/v1/model/qwen/qwen3.5-35b-a3b",
            json!({"data": {"pricing": {"prompt": "0.000003", "completion": "0.000015"}}}),
        )
        .prevent_stray_requests();
    let browser = sign_in_administrator(&app).await;
    let openrouter = [
        ("name", "qwen/qwen3.5-35b-a3b"),
        ("provider", "openrouter"),
        ("address", ""),
        ("api_key", KEY),
    ];
    add(&app, &browser, vllm(&openrouter)).await?;

    list(&app, &browser)
        .await
        .assert_inertia()
        .first("models", |model| {
            model
                .equals("address", "https://openrouter.ai/api/v1")
                .equals("price.input", "3.000000")
                .equals("price.output", "15.000000")
                .etc()
        });
    Ok(())
}
