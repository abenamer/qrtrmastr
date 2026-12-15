---
type: Architecture Decision
title: The window fetches from Gmail for a person with an OAuth client of their own
description: Why the desktop window offers the fetch from the Gmail API to each person as an option for experienced developers, what it warns, how the client secret and the sign-in are kept, what could go wrong, and how each change of it is reviewed.
tags: [decision, desktop, app, gmail, security]
generated: { by: "process:claude-code", at: "2026-12-02T10:30:00Z" }
updated: 2026-12-15
sources:
  - id: gmail
    resource: ../../src/adapters/mail/gmail.rs
    title: The Gmail API adapter
  - id: adapter
    resource: ../../src/adapters/app/mod.rs
    title: The inbound adapter of the window
  - id: runbook
    resource: ../runbooks/gmail-fetch.md
    title: Fetch new receipts from Gmail, for the command
  - id: adr-0013
    resource: 0013-new-receipts-are-fetched-from-the-gmail-api.md
    title: ADR 0013, new receipts are fetched from the Gmail API
  - id: adr-0033
    resource: 0033-the-desktop-window-is-a-thin-tauri-shell.md
    title: ADR 0033, the desktop window is a thin Tauri shell
---

# ADR 0034: The window fetches from Gmail for a person with an OAuth client of their own

## Status

Accepted by the maintainer on 2026-12-02. He decided each point of the Context on that day, read the record on its branch, asked for one change, to the statement of the risk, and then accepted the record. Step 1 is built and step 2 is not. Since 2026-12-15 step 2 is not planned: the maintainer said that the fetch with an OAuth client of the person is a workaround ([ADR 0046](/decisions/0046-the-fetch-from-gmail-is-a-workaround-and-its-open-findings-stay-as-limits.md)).

## Context

`qm fetch` reads the receipts that arrived since the last import from the Gmail API ([ADR 0013](/decisions/0013-new-receipts-are-fetched-from-the-gmail-api.md)). A person makes a project in Google Cloud and an OAuth client for it, and signs in one time. The maintainer did this for his mailbox. The desktop window ([ADR 0033](/decisions/0033-the-desktop-window-is-a-thin-tauri-shell.md)) reads a Takeout export only.

The maintainer wants the fetch in the window, for himself first. His decisions:

* The option is in the window for each person. A first plan showed it only when a file with an OAuth client was in the data folder. He chose to show it: a thing that is in the program is said to be in the program.
* The option is for experienced developers. The screen says so before anything else, in his words: "DO NOT USE THIS OPTION IF YOU HAVE NEVER USED GOOGLE CLOUD TO ACCESS YOUR GMAIL BEFORE. THIS IS FOR EXPERIENCED DEVELOPERS ONLY."
* A person uses it at their own risk, and the screen says that plainly.
* A person gives the client ID and the client secret in a form of the window. A file that the person puts into the data folder was the other way; he chose the form.
* A guide says how to make the OAuth client.
* The security review of each change of this option is heavier than the review of another change. That the option is for few people is no protection.
* The work is done before step 3 of ADR 0033.

What the option adds to the window. The window of ADR 0033 opens no connection and holds no secret. With this option the program behind the window opens connections to Google, holds a client secret, and holds a sign-in that can read each mail of the mailbox.

## Decision

The screen:

* The screen "Get your receipts" gets a part "Advanced: fetch from Gmail", below the export. It is closed at first.
* The first text of the part is the warning of the maintainer, word for word and in capital letters: "DO NOT USE THIS OPTION IF YOU HAVE NEVER USED GOOGLE CLOUD TO ACCESS YOUR GMAIL BEFORE. THIS IS FOR EXPERIENCED DEVELOPERS ONLY."
* Below it is the statement of the risk: "This gives the program permission to read your Gmail. You make and control that permission in your own Google account. The program asks Gmail for the mail of the senders of receipts, of the grocers FreshDirect and Weee and of restaurant platforms, and stores only the items that it finds, but the permission is for all your mail. The client secret and the sign-in are kept in plain files on this computer. They are not encrypted. Each program that you run can read them, and so can each person who can open your files or a copy of them, such as a backup. A person or a program that has these files can read all your Gmail, until you end the permission in your Google account. No person reviews this setup for you or helps you with it. You use it at your own risk. If you are not sure, use the export." The sentence about the senders names the two grocers since 2026-12-13 ([ADR 0041](/decisions/0041-receipts-of-weee-and-a-next-order-for-each-grocer.md), R16); before that day it was: "The program asks Gmail for the mail of the senders of receipts and stores only the items that it finds, but the permission is for all your mail."
* The form does nothing until the person marks a box: "I understand, and I use this at my own risk."
* The program, and not only the page, shall refuse an OAuth client, a sign-in and a fetch until the person marked the box. The program stores the mark with the OAuth client, in the same file. A fetch uses a stored client only when the file has the mark: a file that a person wrote by hand without it is not used.
* The system shall keep the warning and the statement on the screen each time the part is open, also after the person gave an OAuth client.
* A test shall fail when the page does not hold the warning word for word.

The OAuth client:

* The person makes it: a project of their own in Google Cloud, a client of the type "Desktop app". The installer holds no client ID, no client secret and no sign-in of any person.
* The form has a field for the client ID and a field for the client secret. The field of the secret hides what is typed.
* The page gives the two values to the program one time. The system shall not give the client secret back to the page. After that the page knows three things: that an OAuth client is stored, the client ID, and whether a sign-in is stored.
* The system shall refuse a value that has not the form of a client ID or of a client secret of Google, and shall store nothing of it. The form: a client ID is letters, digits, `-` and `_`, at most 120, before `.apps.googleusercontent.com`; a client secret is 16 to 128 letters, digits, `-` and `_`. Google documents no form; the rule keeps out a text that is plainly another thing. A password of such characters only passes it.
* The program keeps the two values in a file of the data folder of the window, beside the database. On macOS only the person can read the file (mode 0600). On Windows the file has the permissions of the folder of the person.
* One button removes the OAuth client and the sign-in from the computer. The screen then says that the permission is still in the Google account and where the person ends it.

The sign-in:

* It is the sign-in of `qm gmail login`, with the same code: the program makes an address of Google with a challenge and a state, the person approves read-only access in a browser, the browser goes to an address that starts with `http://127.0.0.1:8765`, where nothing listens, and the person copies that address into the window.
* The window shows the address of Google as text, with a button that copies it. The address holds the challenge and the state. The verifier of the challenge stays in the program and never gets to the page. The window opens no browser. So the window needs no new permission of Tauri, and no program listens on a port.
* The system shall refuse a pasted address whose state is not the one of this sign-in.
* The program keeps the refresh token in `gmail-token.json` in the data folder, as the command does. The page never gets it.

The fetch:

* A button "Fetch new receipts" runs the fetch of `qm fetch`: the mail of the senders that the program knows, received since a week before the newest stored message. The count of messages on the screen is the count of the import.
* The window runs a fetch when it opens, when an OAuth client and a sign-in are stored. With no sign-in the window opens no connection by itself. A fetch that fails says why on the screen and stops nothing else.
* One import or one fetch runs at a time.
* A fetch reads 500 messages at most, as `qm fetch` does. Gmail gives the newest mail first. When a fetch read 500, the screen shall say that older mail was possibly not read and that an export is the way to it: a later fetch starts a week before the newest stored message and does not go back.
* When a shop of Square got the answer "food" after a fetch, the window reads from Gmail again from the moment from which that fetch read, and not from a week before the newest stored message, which the fetch moved. The program keeps the moment while it runs; the page does not give it.
* The program stores of a mail what an import stores: the items of a receipt, and no subject and no body ([ADR 0021](/decisions/0021-store-the-extracted-items-and-not-the-mail.md)).
* The window does not fetch while it is closed. A person who wants that makes a task of the operating system that runs `qm fetch`.

Where the code is:

* A thing that the screen shows or does is a method of `App` in `src/adapters/app`, with a test in `tests/app.rs` (ADR 0033). The shell passes values through.
* The connections are made by the Gmail adapter that exists, from Rust. The page opens no connection, and the content security policy of ADR 0033 does not change.
* The adapter talks to three hosts: `accounts.google.com` in the address that the person opens, and `oauth2.googleapis.com` and `gmail.googleapis.com` from the program. It follows no redirect.

The guide:

* A runbook for the window, beside [Fetch new receipts from Gmail](/runbooks/gmail-fetch.md). Its first line is the warning. Its second part is how to undo each step: remove the OAuth client in the window, and end the permission in the Google account.
* It says that a sign-in ends after seven days while the consent screen of the project has the status "Testing".
* It tells no person to share an OAuth client, and gives none.

## What could go wrong

The review of each change reads the change against this list. Each line that says "shall" gets a test where a test can show it.

1. The client secret or the refresh token gets into a log, a text of an error, the page or the database. The system shall hold both as secrets in memory, and shall give neither to the page, to a log or to an error.
2. The page starts a fetch or a sign-in that the person did not ask for. A text of a receipt is shown in the page; when the page shows it as HTML, a script of a restaurant can run. The system shall put each text of the program into the page as text (ADR 0033), and no command of this option shall take a host, an address of an API or a path from the page.
3. Another program of the computer gives the window an answer of a sign-in. The system shall take the answer only from the address that the person pastes, and shall compare its state. No program listens on a port.
4. The program talks to a host that is not one of Google. The system shall build each address from the three hosts in the code, shall follow no redirect, and shall take no host from a file of the person or from the page.
5. Another program of the computer, or a person who gets the files or a backup of them, reads the file of the OAuth client and of the sign-in. With the two, that program or person can read each mail of the mailbox, from any computer, until the person ends the permission in the Google account. Not prevented. The statement of the risk says so in these words, and the guide says it again where it tells how to end the permission.
6. A mail body or a subject is stored or printed. The system shall store what an import stores and shall log no body and no subject.
7. A person pastes another secret into the form, for example a password. The system shall refuse a value that has not the form of an OAuth client of Google, and shall not show it again.
8. A step of the guide is wrong and a person gives away more than they know: an OAuth client that is shared, or a secret in a place that others read. The review reads the guide as it reads code.
9. The warning or the statement is made softer or is removed by a later change. A test holds the warning word for word.
10. The statement says less than the program does. When a change makes the program store or send more, the same change corrects the statement.

## The review of each change

Each commit of this option has the review of the commit protocol ([ADR 0002](/decisions/0002-pull-requests-and-the-security-review-on-every-commit.md)) and these:

* The review reads the change that is added to git. On 2026-12-02 the `/security-review` skill showed an empty change or an earlier commit four times; the session checks what the skill read, and the log says when it was not the pending change.
* A second reader that does not know the reasoning of the session reads the paths of the client secret, of the sign-in and from the page to the shell. Its findings are in the log beside those of the session.
* The log names each line of the list above that the change touches, and what the review found for it.
* What the review did not read is in the log and in the pull request.

## Consequences

* The window is no longer a program that opens no connection. A person who gives no OAuth client has a window that opens none, as before.
* The client secret goes through the page one time. The page is the part of the window with the least protection. The maintainer chose the form over a file for the ease of it.
* The client secret and the sign-in are in plain files, and the screen tells the person so, with what a person who has the files can do (a decision of the maintainer on 2026-12-02). A store of secrets of the operating system is not used. It needs a dependency for each system, and the developer cannot run it (ADR 0033).
* A person copies an address two times for a sign-in. It is slow, and it needs no permission to open a browser and no port.
* The box guards against a fault of the page, not against a script that runs in the page: the page tells the program that the box is marked. Such a script could give the program another OAuth client or start a fetch. It could not read the client secret or the sign-in, and could name no host and no file.
* The moment of the last fetch is kept while the program runs. When the window is closed between a fetch and the answer about a shop, a receipt of that shop that is older than a week before the newest stored message is read from an export only.
* The developer cannot run the window. The screen is checked in a headless browser with a stand-in; the behaviour is tested in the library; the shell is compiled in the workflow.
* The maintainer has an OAuth client and a sign-in in WSL. He gives the same client in the form and signs in again in the window, or copies `gmail-token.json` into the data folder of the window.
* Google reviews no OAuth client here: each person is the developer and the one user of their own client. The rules of Google for a client that is given to other people do not apply. This was not checked again with the pages of Google on 2026-12-02.

## The steps

Two pull requests, before step 3 of ADR 0033:

1. The part of the screen with the warning, the statement and the form; the stored OAuth client; the fetch with a sign-in that is in the data folder already; the fetch when the window opens. The maintainer copies his sign-in from WSL for this step.
2. The sign-in in the window, the button that removes all, and the guide.

A step is done when the installer of its pull request does the thing with the mailbox of the maintainer.

Step 1 is done (see the runs). Step 2 is put after it by the maintainer on 2026-12-02, with no day: it is on his list of later work. Until it is built, the option works only for a person who has the `qm` command, because the sign-in file comes from `qm gmail login`, and the text of the screen says so. A person who has the window only cannot sign in.

## Runs

* Step 1, on 2026-12-02. `tests/app.rs`, 11 more tests, 18 in all, with a local server in the place of Google: the view of what is stored, as JSON, never holds the secret; no client without the box and none of another form, and the refusal quotes nothing of what was given; no request to Google without a client with the mark and a sign-in, also for a client file without the mark, an empty sign-in and a broken file; a fetch stores a receipt and a second fetch knows it, and the client secret goes to the token endpoint only; a sign-in that Google ended and a Google that fails are errors without a secret; a fetch and an import do not run at one time; after an answer about a shop the fetch reads again from the same moment; a fetch that fails does not move that moment; a fetch of 499, 500 and 503 messages says at 500 that the limit was reached; the page and this record hold the warning and the statement word for word. In the Gmail adapter, 5 more tests: the form of a client at, below and above each limit, and the client file.
* The screen in a headless browser with a stand-in for the program, read by a session: with nothing stored, with a client and a sign-in, and with a client and no sign-in. 17 checks, among them: the form waits for the box; the secret is out of its field after a refusal and after a success; a client ID of markup is shown as text and runs nothing; one fetch at the start only with a client and a sign-in.
* The window on Windows, by the maintainer, on 2026-12-02, from the installer of pull request 81. The form took the client ID and the client secret of his OAuth client. With the sign-in file of `qm gmail login`, copied from WSL into the data folder, the fetch read 17 messages: 4 new and 13 that the store had; 1 grocery order and 2 restaurant orders were new, and 1 receipt has a form that no parser reads. His words: "it works nicely". This is the first call to Google from the window, and step 1 is done by it.
* Not run: the window on macOS.

## Alternatives

* **Show the option only when a file is in the data folder.** The first plan. Not chosen by the maintainer: the option is said plainly, with a warning.
* **A file in place of the form.** The client secret then never goes through the page. Not chosen by the maintainer: the form is easier for a person who follows the guide.
* **The window opens the browser and listens for the answer.** Fewer steps for the person. Not chosen in this record: it needs a permission to open an address and a port on which the program listens, and both are new places for a fault. It can come back when the copy of the address is too slow.
* **One OAuth client of the project for each person.** A person then makes no project in Google Cloud. Not possible for this project, as the session knows the rules of Google: a client that reads mail and is given to the public needs a verification and a security review each year. The rules were not read again on 2026-12-02.
