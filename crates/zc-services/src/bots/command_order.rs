//! Port of `packages/services/src/bots/commandOrder.ts` (12 lines).
//!
//! No type. Between `help` and `bind` stand the commands that a bot's policy can switch off
//! (`zc_shared::bots::BotCommandPolicy`), by their names in the settings.
//!
//! Proven by the `command-order` row of lanes/t26/group_c_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

/// The commands of a bot in the order of its menu.
pub const BOT_MENU_COMMAND_ORDER: [&str; 9] = [
    "help",
    "status",
    "new",
    "workspace",
    "model",
    "mode",
    "thoughtLevel",
    "reply",
    "bind",
];

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../../lanes/t26/group_c_probe.out");

    #[test]
    fn the_menu_has_the_order_of_the_original() {
        let row = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .find(|row| row["kind"] == "command-order")
            .expect("the record holds the row");
        assert_eq!(serde_json::json!(BOT_MENU_COMMAND_ORDER), row["answer"]);
    }
}
