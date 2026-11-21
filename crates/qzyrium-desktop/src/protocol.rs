use std::borrow::Cow;
use wry::http::{Response, StatusCode};

pub fn handle_qzyrium_request(
    _webview_id: wry::WebViewId,
    request: wry::http::Request<Vec<u8>>,
) -> Response<Cow<'static, [u8]>> {
    let raw_path = request.uri().path();
    let decoded_path = urlencoding::decode(raw_path).unwrap_or(std::borrow::Cow::Borrowed(raw_path));

    if let Some((bytes, mime)) = qzyrium_ui::get_asset(&decoded_path) {
        Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", mime)
            .header("Access-Control-Allow-Origin", "*")
            .header("Cache-Control", "no-cache")
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| {
                Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(Cow::Borrowed(b"Internal Error" as &[u8]))
                    .unwrap()
            })
    } else {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header("Content-Type", "text/plain")
            .body(Cow::Borrowed(b"Asset not found" as &[u8]))
            .unwrap()
    }
}
