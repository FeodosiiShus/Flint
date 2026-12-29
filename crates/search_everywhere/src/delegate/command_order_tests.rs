use super::*;
use gpui::SharedString;

#[test]
fn actions_are_listed_by_name() {
    let command = |name: &'static str| {
        let action: Box<dyn Action> = Box::new(zed_actions::ChangeKeybinding {
            action: name.to_string(),
        });
        (SharedString::from(name), action)
    };
    let (commands, candidates) = SearchEverywhereDelegate::build_commands(vec![
        command("Zebra"),
        command("Alpha"),
        command("Middle"),
    ]);
    let names = ["Alpha", "Middle", "Zebra"];
    assert!(
        commands
            .iter()
            .map(|command| command.name.as_ref())
            .eq(names)
    );
    // A match is looked up by the id of its candidate.
    for (index, candidate) in candidates.iter().enumerate() {
        assert_eq!(candidate.id, index);
        assert_eq!(candidate.string, commands[index].name);
    }
}
