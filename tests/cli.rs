//! Tests of the `qm` binary as a user starts it: the composition root, the reading of the
//! environment, and the exit status (REAS-TEST-001). Each test starts the program that cargo
//! built, with an environment that the test names in full and in a directory of its own. The
//! program looks for a `.env` file in its directory and then in each directory above it; an
//! empty one in the directory of the test ends that search, so no file and no variable of the
//! developer is read. No test needs a server: the database is a file in the directory of
//! the test (ADR 0032).
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Runs `qm` with the arguments and the variables, and nothing else in its environment. The
/// working directory and the home directory are `dir`, and the standard input is empty and
/// is no terminal.
fn qm(dir: &Path, variables: &[(&str, &str)], arguments: &[&str]) -> Output {
    std::fs::write(dir.join(".env"), "").expect("an empty .env that ends the search");
    Command::new(env!("CARGO_BIN_EXE_qm"))
        .args(arguments)
        .env_clear()
        .env("HOME", dir)
        .env("QM_CONFIG", dir.join("config.toml"))
        .envs(variables.iter().copied())
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("the program starts")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn a_command_makes_its_database_file_and_needs_no_variable_and_no_migration_by_hand() {
    let dir = tempfile::tempdir().expect("a directory");
    // No variable names a database: the file is in the state directory, below the home.
    let output = qm(dir.path(), &[], &["due", "--simple"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).starts_with("0 orders;"),
        "{}",
        stdout(&output)
    );
    let file = dir.path().join(".local/state/qrtrmastr/qm.sqlite");
    assert!(file.is_file(), "{}", file.display());

    // A file that `QM_DATABASE` names, in a folder that is not there yet.
    let named = dir.path().join("chosen/deeper/my.sqlite");
    let variables = [("QM_DATABASE", named.to_str().expect("text"))];
    let output = qm(
        dir.path(),
        &variables,
        &["swap", "add", "rice", "brown rice"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(named.is_file());
    // The database is the one file: no journal and no log stays beside it after a command.
    let beside: Vec<String> = std::fs::read_dir(named.parent().expect("a folder"))
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(beside, ["my.sqlite"]);
    // The swap is in the named file and not in the other.
    let listed = qm(dir.path(), &variables, &["swap"]);
    assert!(
        stdout(&listed).contains("rice -> brown rice"),
        "{}",
        stdout(&listed)
    );
    let other = qm(dir.path(), &[], &["swap"]);
    assert!(
        stdout(&other).starts_with("no home swaps"),
        "{}",
        stdout(&other)
    );

    // A place where no file can be: the command fails and says what it did.
    std::fs::write(dir.path().join("a-file"), "x").expect("a file");
    let below_a_file = dir.path().join("a-file/my.sqlite");
    let output = qm(
        dir.path(),
        &[("QM_DATABASE", below_a_file.to_str().expect("text"))],
        &["due"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("the folder of the database"),
        "{}",
        stderr(&output)
    );
    assert_eq!(stdout(&output), "");
}

#[test]
fn the_sign_in_needs_both_values_of_the_client_and_a_terminal() {
    let dir = tempfile::tempdir().expect("a directory");
    let state = dir.path().join("state");
    let state = state.to_str().expect("a path of text");
    // One value, or a value of spaces only, is no client.
    for variables in [
        vec![("QM_GMAIL_CLIENT_ID", "id.apps.example")],
        vec![("QM_GMAIL_CLIENT_SECRET", "secret-1")],
        vec![
            ("QM_GMAIL_CLIENT_ID", "id.apps.example"),
            ("QM_GMAIL_CLIENT_SECRET", "  "),
        ],
        vec![
            ("QM_GMAIL_CLIENT_ID", " "),
            ("QM_GMAIL_CLIENT_SECRET", "secret-1"),
        ],
    ] {
        let mut all = vec![("QM_STATE", state)];
        all.extend(variables.iter().copied());
        let output = qm(dir.path(), &all, &["gmail", "login"]);
        assert_eq!(output.status.code(), Some(1), "{variables:?}");
        let text = stderr(&output);
        assert!(text.contains("QM_GMAIL_CLIENT_ID"), "{variables:?}: {text}");
        assert!(!text.contains("secret-1"), "{text}");
    }
    // With both values the command comes to the question that needs a person, and stops
    // there: the test gives it no terminal. It prints no address and no secret.
    let output = qm(
        dir.path(),
        &[
            ("QM_STATE", state),
            ("QM_GMAIL_CLIENT_ID", "id.apps.example"),
            ("QM_GMAIL_CLIENT_SECRET", "secret-1"),
        ],
        &["gmail", "login"],
    );
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.contains("run it in a terminal"), "{text}");
    assert!(!text.contains("QM_GMAIL_CLIENT_ID"), "{text}");
    assert!(!text.contains("secret-1"), "{text}");
    assert!(!text.contains("accounts.google.com"), "{text}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn the_token_of_the_sign_in_is_looked_for_in_the_state_directory_that_is_set() {
    // `qm fetch` reads the token before it opens a connection, so its error names the place.
    let dir = tempfile::tempdir().expect("a directory");
    let client = [
        ("QM_GMAIL_CLIENT_ID", "id.apps.example"),
        ("QM_GMAIL_CLIENT_SECRET", "secret-1"),
    ];
    let state = dir.path().join("chosen");
    let state_text = state.to_str().expect("a path of text");
    let mut with_state = client.to_vec();
    with_state.push(("QM_STATE", state_text));
    let output = qm(dir.path(), &with_state, &["fetch"]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.contains("no Gmail sign-in is stored at"), "{text}");
    assert!(
        text.contains(state.join("gmail-token.json").to_str().expect("text")),
        "{text}"
    );
    assert!(!text.contains("secret-1"), "{text}");

    // An empty value is no value: the place is then the state directory of the user, below
    // the home directory, and not the working directory.
    let mut with_empty = client.to_vec();
    with_empty.push(("QM_STATE", ""));
    let output = qm(dir.path(), &with_empty, &["fetch"]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(text.contains("no Gmail sign-in is stored at"), "{text}");
    assert!(!text.contains("chosen"), "{text}");
    assert!(
        text.contains(dir.path().join(".local").to_str().expect("text")),
        "{text}"
    );
}

#[test]
fn an_import_needs_no_redaction_terms_and_goes_on_to_the_export() {
    let dir = tempfile::tempdir().expect("a directory");
    // A configuration file of before 2026-11-24, with a `[redaction]` section and a key in
    // it that was an error for a day. Until that day the import asked for the terms. It stores no text of a mail now, so it has
    // nothing to redact: it goes on to the export, which this test does not have.
    std::fs::write(
        dir.path().join("config.toml"),
        "[redaction]\nnames = [\"Pat Example\"]\naddress_line = [\"12 Example Street\"]\n\
         [recommend]\nmin_purchases = 3\n",
    )
    .expect("the file");
    let output = qm(dir.path(), &[], &["import", "--takeout", "/no/such/export"]);
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    // The section of a file of before is not read: no key of it is an error, and no value
    // of it is printed.
    assert!(!text.contains("redaction"), "{text}");
    assert!(
        !text.contains("address_line") && !text.contains("Example"),
        "{text}"
    );
    assert!(text.contains("cannot read the mail source"), "{text}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn an_addition_without_a_reason_and_without_a_terminal_is_refused() {
    let dir = tempfile::tempdir().expect("a directory");
    let output = qm(dir.path(), &[], &["add", "miso", "paste"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("say why with --reason"),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn the_commands_reach_a_database_and_each_rule_of_due_prints_its_own_report() {
    let dir = tempfile::tempdir().expect("a directory");
    let run = |arguments: &'static [&'static str]| {
        let dir = dir.path().to_path_buf();
        // The program blocks, so it runs on a thread for blocking work.
        tokio::task::spawn_blocking(move || {
            let file = dir.join("qm.sqlite");
            qm(
                &dir,
                &[("QM_DATABASE", file.to_str().expect("text"))],
                arguments,
            )
        })
    };

    let first = run(&["migrate"]).await.expect("the task");
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert!(
        stdout(&first).ends_with("10 applied now, 0 already applied\n"),
        "{}",
        stdout(&first)
    );
    assert_eq!(stdout(&first).lines().count(), 11);
    let second = run(&["migrate"]).await.expect("the task");
    assert_eq!(stdout(&second), "0 applied now, 10 already applied\n");

    // The default is the habit rule; each of the two flags gives its own rule.
    let habit = run(&["due", "--as-of", "2026-03-27"])
        .await
        .expect("the task");
    assert_eq!(habit.status.code(), Some(0), "{}", stderr(&habit));
    assert!(
        stdout(&habit).starts_with("as of 2026-03-27, 0 orders\n\nESSENTIALS:"),
        "{}",
        stdout(&habit)
    );
    let simple = run(&["due", "--simple"]).await.expect("the task");
    assert_eq!(
        stdout(&simple),
        "0 orders; items in at least half of them and missing from the last:\nnone\n"
    );
    let gap = run(&["due", "--gap", "--as-of", "2026-03-27"])
        .await
        .expect("the task");
    assert_eq!(
        stdout(&gap),
        "as of 2026-03-27, 0 orders, usual gap between orders unknown\nnothing is due\n"
    );
}

#[tokio::test]
async fn the_recipes_of_the_commands_are_the_kept_ones_and_a_new_database_has_none() {
    use qrtrmastr::adapters::sqlite::SqliteStore;
    use qrtrmastr::application::ports::KeptRecipes;
    use qrtrmastr::domain::recipe_page::{
        DishName, IngredientLine, KeptRecipe, PageAddress, PageRecipe,
    };

    let dir = tempfile::tempdir().expect("a directory");
    let file = dir.path().join("qm.sqlite");
    let run = |arguments: &'static [&'static str]| {
        let dir = dir.path().to_path_buf();
        tokio::task::spawn_blocking(move || {
            let file = dir.join("qm.sqlite");
            qm(
                &dir,
                &[("QM_DATABASE", file.to_str().expect("text"))],
                arguments,
            )
        })
    };

    // The program comes with no recipe: a new database lists none, and no name finds one.
    let none = run(&["recipe"]).await.expect("the task");
    assert_eq!(none.status.code(), Some(0), "{}", stderr(&none));
    assert!(
        stdout(&none).starts_with("no recipe is kept\n"),
        "{}",
        stdout(&none)
    );
    for name in [
        &["recipe", "margherita", "pizza"],
        &["recipe", "fried", "rice"],
        &["basket", "tuna roll", ""],
    ] as [&'static [&'static str]; 3]
    {
        let refused = run(name).await.expect("the task");
        assert_eq!(refused.status.code(), Some(1), "{name:?}");
        assert!(
            stderr(&refused).contains("no recipe"),
            "{}",
            stderr(&refused)
        );
    }

    // A recipe that the person kept, as the window stores it.
    let store = SqliteStore::open(&file).await.expect("the database");
    let kept = KeptRecipe::of_page(
        DishName::parse("Fried Rice").expect("a dish"),
        PageAddress::parse("https://kitchen.example.com/fried-rice").expect("an address"),
        PageRecipe {
            title: "Weeknight Fried Rice".to_owned(),
            makes: Some("2 servings".to_owned()),
            lines: ["2 cups cooked rice", "1 egg, beaten", "Salt"]
                .into_iter()
                .map(|line| IngredientLine::of(line.to_owned()))
                .collect(),
        },
        jiff::civil::date(2026, 12, 3),
    )
    .expect("a kept recipe");
    assert!(store.keep(&kept).await.expect("kept"));
    drop(store);

    let list = run(&["recipe"]).await.expect("the task");
    assert_eq!(
        stdout(&list),
        "1 recipes\nFried Rice (2 servings; kitchen.example.com)\n    for: Fried Rice\nqm recipe NAME shows one\n"
    );
    let one = run(&["recipe", "fried", "rice"]).await.expect("the task");
    assert_eq!(one.status.code(), Some(0), "{}", stderr(&one));
    let text = stdout(&one);
    assert!(
        text.contains("1 egg, beaten") && text.contains("https://kitchen.example.com/fried-rice"),
        "{text}"
    );
    let basket = run(&["basket", "fried rice"]).await.expect("the task");
    assert_eq!(basket.status.code(), Some(0), "{}", stderr(&basket));
    assert!(stdout(&basket).contains("egg"), "{}", stdout(&basket));
}

/// ADR 0041, R17: the layouts of the mail of Weee, with each letter and digit masked.
#[test]
fn an_outline_of_the_mail_of_weee_prints_its_layout_and_makes_no_database() {
    let dir = tempfile::tempdir().expect("a directory");
    let mail = |from: &str, subject: &str, id: &str, dish: &str| {
        format!(
            "From sender@mail.example Tue Mar  3 06:15:00 2026\nFrom: {from}\nSubject: {subject}\n\
             Date: Tue, 3 Mar 2026 06:15:00 -0500\nMessage-ID: <{id}@mail.example>\n\
             Content-Type: text/html; charset=utf-8\n\n\
             <html><body><table><tr><td>{dish}</td><td>$4.50</td></tr>\
             <tr><td>Subtotal</td><td>$4.50</td></tr></table></body></html>\n\n"
        )
    };
    let weee = ["noreply", "sayweee.com"].join("@");
    let export = dir.path().join("All mail");
    std::fs::write(
        &export,
        [
            mail(
                &weee,
                "Order Confirmation Notification",
                "w1",
                "Jasmine Rice",
            ),
            mail(&weee, "Fresh deals this week", "w2", "Offer"),
            mail(
                "Someone <someone@example.org>",
                "Order Confirmation Notification",
                "o1",
                "Other",
            ),
        ]
        .concat(),
    )
    .expect("the export");
    let export = export.to_str().expect("text");

    let output = qm(
        dir.path(),
        &[],
        &["outline", "--takeout", export, "--platform", "weee"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.starts_with("messages read 3, of this platform and kind 1,"),
        "{text}"
    );
    assert!(text.contains("1 layout(s)"), "{text}");
    assert!(text.contains("Subtotal"), "{text}");
    for word in ["Jasmine", "Rice", "4.50", "Offer", "Other"] {
        assert!(!text.contains(word), "{word}");
    }
    // The other mail of the sender is of the kind "unknown" (R9).
    let unknown = qm(
        dir.path(),
        &[],
        &[
            "outline",
            "--takeout",
            export,
            "--platform",
            "weee",
            "--kind",
            "unknown",
        ],
    );
    assert!(
        stdout(&unknown).starts_with("messages read 3, of this platform and kind 1,"),
        "{}",
        stdout(&unknown)
    );
    // The command stores nothing: it makes no database file.
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .expect("the directory")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert!(
        !files
            .iter()
            .any(|name| name.to_string_lossy().contains("sqlite")),
        "{files:?}"
    );
}
