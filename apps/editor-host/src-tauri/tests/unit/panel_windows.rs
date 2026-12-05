use super::*;

#[test]
fn detached_windows_only_accept_a_blank_document() {
	assert!(panel_url("about:blank"));
	for url in [
		"about:blank?url=x",
		"about:blank#panel",
		"http://tauri.localhost/",
		"file:///index.html",
		"https://example.org/",
		"javascript:void(0)",
		"data:text/html,x",
	] {
		assert!(!panel_url(url));
	}
}
