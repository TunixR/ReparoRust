use laravel::inertia::RootPage;
use laravel::view::Html;

pub fn render(page: &RootPage<'_>) -> laravel::Result<Html> {
    let view = match page.page().component.as_ref() {
        "SignIn" => "stopgaps.sign_in",
        _ => "stopgaps.any_page",
    };
    page.view(view).render()
}
