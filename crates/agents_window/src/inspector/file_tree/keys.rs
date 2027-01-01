use gpui::actions;

actions!(
    agents_window,
    [
        CollapseAllEntries,
        CollapseSelectedEntry,
        CopyTreeEntries,
        CopyTreePath,
        CopyTreeRelativePath,
        DuplicateTreeEntries,
        ExpandSelectedEntry,
        OpenTreeEntry,
        RenameTreeEntries,
        TrashTreeEntries,
    ]
);
