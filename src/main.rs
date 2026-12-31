//! Starts a command with the real Kakao server and this user's storage.

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::{env, io};

    use kakao_task::api::KakaoClient;
    use kakao_task::browser::open_browser;
    use kakao_task::change_log::FileChangeLog;
    use kakao_task::cli::{Cli, EXIT_ERROR};
    use kakao_task::credentials::CredentialStore;
    use kakao_task::dpapi::DpapiCipher;
    use kakao_task::login::{read_app_key, LoginFlow};
    use kakao_task::tokens::StoredTokens;

    let Some(base) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty())
    else {
        eprintln!("Error: LOCALAPPDATA is not set.");
        return ExitCode::from(EXIT_ERROR);
    };
    let directory = PathBuf::from(base).join("kakao-task");
    let new_store =
        || CredentialStore::new(directory.clone(), Box::new(DpapiCipher));
    let tokens = Arc::new(StoredTokens::new(new_store()));
    let cli = Cli {
        store: new_store(),
        login_flow: LoginFlow::new(),
        read_key: Box::new(read_app_key),
        open_browser: Box::new(open_browser),
        client: KakaoClient::new(tokens),
        log: Arc::new(FileChangeLog::new(directory.clone())),
    };
    // An argument that is not valid Unicode leaves none at all, which
    // shows the usage text.
    let args: Option<Vec<String>> = env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok())
        .collect();
    let exit_code = cli.run(
        &args.unwrap_or_default(),
        &mut io::stdout(),
        &mut io::stderr(),
    );
    ExitCode::from(exit_code)
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("Error: kakao-task runs on Windows only.");
    ExitCode::FAILURE
}
