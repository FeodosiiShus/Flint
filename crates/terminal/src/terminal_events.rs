use super::*;

pub(super) fn process_resize_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        &InternalEvent::Resize(new_bounds) => {
            let new_bounds = normalize_terminal_bounds(new_bounds);
            trace!("Resizing: new_bounds={new_bounds:?}");

            let columns_changed =
                terminal.last_content.terminal_bounds.num_columns() != new_bounds.num_columns();
            terminal.last_content.terminal_bounds = new_bounds;

            if let TerminalType::Pty {
                resources: PtyResources::Active(pty_tx),
                ..
            } = &terminal.terminal_type
            {
                pty_tx.resize(new_bounds);
            }

            resize(term, new_bounds);
            terminal.cwd_history_total_lines = None;
            if columns_changed {
                terminal.reset_cwd_history();
            }
            // If there are matches we need to emit a wake up event to
            // invalidate the matches and recalculate their locations
            // in the new terminal layout
            if !terminal.matches.is_empty() {
                cx.emit(Event::Wakeup);
            }
        }
        InternalEvent::Clear => {
            trace!("Clearing");
            clear_saved_screen(term);
            terminal.reset_cwd_history();
            cx.emit(Event::Wakeup);
        }
        _ => return false,
    }
    true
}

pub(super) fn process_scroll_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    window: &mut Window,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        InternalEvent::Scroll(scroll) => {
            trace!("Scrolling: scroll={scroll:?}");
            scroll_display(term, *scroll);
            terminal.refresh_hovered_word(window, cx);

            if terminal.vi_mode_enabled {
                update_vi_cursor_for_scroll(term, *scroll);
                if let Some(selection_head) = update_selection_to_vi_cursor(term) {
                    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                    if let Some(selection_text) = selection_text(term) {
                        cx.write_to_primary(ClipboardItem::new_string(selection_text));
                    }

                    terminal.selection_head = Some(selection_head);
                    cx.emit(Event::SelectionsChanged)
                }
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn process_selection_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        InternalEvent::SetSelection(selection) => {
            trace!("Setting selection: selection={selection:?}");
            set_term_selection(term, selection.as_ref());

            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if let Some(selection_text) = selection_text(term) {
                cx.write_to_primary(ClipboardItem::new_string(selection_text));
            }

            if let Some(selection) = selection {
                terminal.selection_head = Some(selection.head);
            }
            cx.emit(Event::SelectionsChanged)
        }
        InternalEvent::UpdateSelection(position) => {
            trace!("Updating selection: position={position:?}");
            let (point, side) = grid_point_and_side(
                *position,
                terminal.last_content.terminal_bounds,
                display_offset(term),
            );

            if update_term_selection(term, point, side) {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if let Some(selection_text) = selection_text(term) {
                    cx.write_to_primary(ClipboardItem::new_string(selection_text));
                }

                terminal.selection_head = Some(point);
                cx.emit(Event::SelectionsChanged)
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn process_copy_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        InternalEvent::Copy(keep_selection) => {
            trace!("Copying selection: keep_selection={keep_selection:?}");
            if let Some(txt) = selection_text(term).filter(|text| !text.is_empty()) {
                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                if !keep_selection.unwrap_or_else(|| {
                    let settings = TerminalSettings::get_global(cx);
                    settings.keep_selection_on_copy
                }) {
                    terminal.events.push_back(InternalEvent::SetSelection(None));
                }
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn process_vi_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    window: &mut Window,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        InternalEvent::ScrollToPoint(point) => {
            trace!("Scrolling to point: point={point:?}");
            scroll_to_point(term, *point);
            terminal.refresh_hovered_word(window, cx);
        }
        InternalEvent::MoveViCursorToPoint(point) => {
            trace!("Move vi cursor to point: point={point:?}");
            vi_goto_point(term, *point);
            terminal.refresh_hovered_word(window, cx);
        }
        InternalEvent::ToggleViMode => {
            trace!("Toggling vi mode");
            terminal.vi_mode_enabled = !terminal.vi_mode_enabled;
            toggle_term_vi_mode(term);
        }
        InternalEvent::ViMotion(motion) => {
            trace!("Performing vi motion: motion={motion:?}");
            vi_motion(term, *motion);
        }
        _ => return false,
    }
    true
}

pub(super) fn process_hyperlink_event(
    terminal: &mut Terminal,
    term: &mut AlacrittyTerm,
    event: &InternalEvent,
    cx: &mut Context<Terminal>,
) -> bool {
    match event {
        InternalEvent::FindHyperlink(position, open) => {
            trace!("Finding hyperlink at position: position={position:?}, open={open:?}");

            let point = grid_point(
                *position,
                terminal.last_content.terminal_bounds,
                display_offset(term),
            );

            match terminal.hyperlink_regex_searches.find_from_terminal_point(
                term,
                point,
                terminal.path_style,
            ) {
                Some(hyperlink) => {
                    let working_directory = terminal.working_directory_of_link(&hyperlink, term);
                    terminal.process_hyperlink(hyperlink, *open, working_directory, cx);
                }
                None => {
                    terminal.clear_hyperlink(cx);
                }
            }
        }
        InternalEvent::ProcessHyperlink(hyperlink, open) => {
            let working_directory = terminal.working_directory_of_link(hyperlink, term);
            terminal.process_hyperlink(hyperlink.clone(), *open, working_directory, cx);
        }
        _ => return false,
    }
    true
}
