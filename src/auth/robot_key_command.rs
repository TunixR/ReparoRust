use laravel::console::{Console, command};

use super::robot_keys;

// A stopgap until the cockpit's Robot keys page, which issues keys for an Administrator.
/// Add a Robot key and print it, once.
#[command("robot-key:add")]
pub async fn add_robot_key(
    /// What the key is called in the list of Robot keys.
    name: String,
    /// Which Robot the key is for, or anything else worth knowing about it.
    description: String,
    console: &mut Console,
) -> laravel::Result<()> {
    let issued = robot_keys::issue(&name, &description).await?;
    console.line(&issued.plaintext);
    console.info(format!(
        "Robot key `{}` added. Keep it now: it is never shown again.",
        issued.robot_key.name
    ));
    Ok(())
}
