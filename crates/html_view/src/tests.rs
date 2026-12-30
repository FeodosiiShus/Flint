use std::path::Path;

use super::*;

#[test]
fn only_a_finished_block_that_is_a_page_of_its_own_counts() {
    for (block, is_page) in [
        ("```html\n<!DOCTYPE html>\n<p>Hi</p>\n```", true),
        ("```HTML\n<!-- chart -->\n<html><body></body></html>\n```", true),
        ("~~~htm\n<body>Hi</body>\n~~~", true),
        ("```html\n<style>p{color:red}</style>\n<p>Hi</p>\n```", true),
        ("```html\n<div id=a></div>\n<script>a.textContent=1</script>\n```", true),
        ("```svg\n<?xml version=\"1.0\"?>\n<svg viewBox=\"0 0 1 1\"></svg>\n```", true),
        ("> ```html\n> <!doctype html>\n> ```", true),
        ("```html\n<div>a fragment</div>\n```", false),
        ("```html\n<head-line>no</head-line>\n```", false),
        ("```html\n<!doctype html>\n<p>still being written", false),
        ("```html\n```", false),
        ("```svg\n<path d=\"M0 0\"/>\n```", false),
        ("```rust\n// <!doctype html>\n```", false),
        ("```xml\n<svg></svg>\n```", false),
        ("    <!doctype html>", false),
    ] {
        assert_eq!(page_in_block(block).is_some(), is_page, "{block:?}");
    }
}

#[test]
fn a_page_keeps_its_source_and_takes_its_title() {
    let page = page_in_block("```html\n<!doctype html><title> Sales </title>\n```")
        .expect("a finished page");
    assert_eq!(page.source.as_ref(), "<!doctype html><title> Sales </title>");
    assert_eq!(page.title.as_ref(), "Sales");
}

#[test]
fn html_files_are_pages() {
    for (path, is_page) in [
        ("/a/report.html", true),
        ("/a/REPORT.HTM", true),
        ("/a/report.svg", false),
        ("/a/html", false),
    ] {
        assert_eq!(is_page_file(Path::new(path)), is_page, "{path}");
    }
}
