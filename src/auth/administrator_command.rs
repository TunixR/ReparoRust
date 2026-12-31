use laravel::console::{Console, command};
use laravel::hash::Password;
use laravel::validation::{Validate, ValidationError};

use super::accounts::{self, NewAccount};

#[command(
    "administrator:add",
    about = "Add an Administrator, asking for their password"
)]
pub async fn add_administrator(
    #[arg(help = "The username they sign in with")] username: String,
    console: &mut Console,
) -> laravel::Result<()> {
    let password = console.password("Password").required(true).await?;
    let account = NewAccount {
        username,
        password: Password::from(password),
    };
    account.validate().await.map_err(with_every_reason)?;
    accounts::add_administrator(&account).await?;
    console.info(format!("Administrator `{}` added.", account.username));
    Ok(())
}

fn with_every_reason(error: ValidationError) -> laravel::Error {
    let ValidationError::Invalid(refusal) = error else {
        return error.into();
    };
    let reasons: Vec<&str> = refusal
        .errors()
        .values()
        .flatten()
        .map(String::as_str)
        .collect();
    laravel::Error::msg(reasons.join("\n"))
}
