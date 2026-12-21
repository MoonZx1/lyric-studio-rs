pub fn send_track_notification(title: &str, artist: &str) {
    let summary = format!("🎵 Now Playing: {title}");
    let body = artist.to_string();
    tokio::task::spawn_blocking(move || {
        let _ = notify_rust::Notification::new()
            .summary(&summary)
            .body(&body)
            .show();
    });
}
