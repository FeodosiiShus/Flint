//! Where the sources of a web search lead.

use super::*;

/// Lists one source at `url` and clicks it.
fn click_source<'a>(
    url: &str,
    app_state: &Arc<AppState>,
    cx: &'a mut TestAppContext,
) -> &'a mut VisualTestContext {
    let (_launcher, _cli, view, cx) = open_omp(app_state, cx);
    let search = tool_entry(
        "search",
        "Search",
        ToolKind::Fetch,
        ToolCallStatus::Completed,
        Some("web_search"),
        Some(json!({"query": "gpui"})),
        Some(json!({"details": {"response": {"answer": "It draws.",
            "sources": [{"title": "GPUI", "url": url}]}}})),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(search)]);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    let source = cx
        .debug_bounds_with_prefix("")
        .into_iter()
        .find(|(name, _)| name.ends_with("-source-0"))
        .map(|(name, _)| name)
        .expect("the source is listed");
    click_at(cx, &source);
    draw(cx);
    cx
}

#[gpui::test]
async fn the_sources_of_a_web_search_open_in_the_browser(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let (_launcher, _cli, view, cx) = open_omp(&app_state, cx);
    let search = tool_entry(
        "search",
        "Search",
        ToolKind::Fetch,
        ToolCallStatus::Completed,
        Some("web_search"),
        Some(json!({"query": "gpui"})),
        Some(
            json!({"details": {"response": {"answer": "It draws.", "sources": [
            {"title": "GPUI", "url": "https://gpui.rs"}]}}}),
        ),
    );
    push_entries(&view, cx, vec![ThreadEntry::Tool(search)]);
    click_at(cx, "thread-tool-header-0");
    draw(cx);
    let source = cx
        .debug_bounds_with_prefix("")
        .into_iter()
        .find(|(name, _)| name.ends_with("-source-0"))
        .map(|(name, _)| name)
        .expect("the source is listed");
    click_at(cx, &source);
    draw(cx);
    assert_eq!(cx.opened_url(), None);
    click_at(cx, "MENU_ITEM-Open in Browser");
    assert_eq!(cx.opened_url().as_deref(), Some("https://gpui.rs"));
}

#[gpui::test]
async fn a_source_that_is_no_web_page_is_not_opened(cx: &mut TestAppContext) {
    let app_state = init(cx);
    let cx = click_source("x-app://run", &app_state, cx);
    assert_eq!(cx.opened_url(), None);
    assert!(cx.has_pending_prompt(), "the user is asked");
}
