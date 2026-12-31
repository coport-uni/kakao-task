// Rehearses the login with invented values: hidden prompts, real browser, port 3000, but a stand-in for Kakao.
// Run by a person in a terminal: cargo run --locked --example login_rehearsal
// Kept until check L1 has passed on the real account.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use kakao_task::browser::open_browser;
use kakao_task::login::{read_app_key, LoginFlow};

fn main() {
    println!(
        "REHEARSAL. Type invented words only, never the real key or secret."
    );
    println!("Nothing you type may appear on the screen.");
    let key = read_app_key().expect("both prompts need a word");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || listener.incoming().flatten().for_each(play_kakao));

    let flow = LoginFlow::with_base_url(
        &base_url,
        Duration::from_secs(10),
        3000,
        Duration::from_secs(60),
    );
    match flow.run(&key, open_browser) {
        Ok(login) => {
            let is_kept = login.client_id == key.client_id
                && login.client_secret == key.client_secret;
            println!(
                "PASS: browser opened, code received on port 3000, scopes: {}",
                login.scopes.len()
            );
            println!(
                "Typed values kept unchanged: {is_kept}, lengths {} and {}",
                key.client_id.len(),
                key.client_secret.len()
            );
        }
        Err(error) => println!("FAIL: {error}"),
    }
}

// Sends the browser straight back with a code, and answers the token request.
fn play_kakao(mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first_line = String::new();
    let _ = reader.read_line(&mut first_line);
    let mut body_length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0
            || line.trim().is_empty()
        {
            break;
        }
        if let Some(length) =
            line.to_lowercase().strip_prefix("content-length: ")
        {
            body_length = length.trim().parse().unwrap();
        }
    }
    let _ = reader.read_exact(&mut vec![0; body_length]);
    let target = first_line.split(' ').nth(1).unwrap_or_default();
    let answer = if target.starts_with("/oauth/authorize?") {
        let state = target.split("&state=").nth(1).unwrap_or_default();
        format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:3000/oauth?code=invented&state={state}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    } else if target == "/oauth/token" {
        let body = r#"{"access_token":"invented","expires_in":21600,"refresh_token":"invented","refresh_token_expires_in":5184000,"scope":"talk_calendar_task"}"#;
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    } else {
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
    };
    let _ = stream.write_all(answer.as_bytes());
}
