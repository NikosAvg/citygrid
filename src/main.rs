//! City Grid in a browser, without the desktop shell:
//! `cargo run --release -- [--demo] [--port 7979]`

use citygrid::{Engine, Options};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let demo = args.iter().any(|a| a == "--demo");
    let port: u16 = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)?.parse().ok()).unwrap_or(7979);
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(server) => server,
        Err(e) => {
            eprintln!("cannot listen on port {port}: {e}");
            std::process::exit(1);
        }
    };
    let engine = Engine::start(Options { data: "data".into(), demo });
    println!("City Grid: http://127.0.0.1:{port}");
    for mut request in server.incoming_requests() {
        // Refuse other host names, so another web site cannot read through DNS tricks.
        let local = request.headers().iter().any(|h| {
            h.field.equiv("Host") && {
                let v = h.value.as_str();
                v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}")
            }
        });
        let response = if local {
            let answer = if *request.method() == tiny_http::Method::Post {
                // Another web site cannot send this header without permission we never give.
                if request.headers().iter().any(|h| h.field.equiv("X-CityGrid")) {
                    let mut body = Vec::new();
                    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(request.as_reader(), 4096), &mut body);
                    engine.post(request.url(), &body)
                } else {
                    citygrid::Answer { status: 403, kind: "text/plain", body: b"forbidden".to_vec() }
                }
            } else {
                engine.handle(request.url())
            };
            let header = tiny_http::Header::from_bytes("Content-Type", answer.kind).expect("static header");
            tiny_http::Response::from_data(answer.body).with_status_code(answer.status).with_header(header)
        } else {
            tiny_http::Response::from_data(b"forbidden".to_vec()).with_status_code(403)
        };
        let _ = request.respond(response);
    }
}
