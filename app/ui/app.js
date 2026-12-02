// The screens of the window. Each text that comes from the program is put into the page as
// text, never as HTML: a name of a dish or of a shop is a text of a receipt, which another
// party wrote.
"use strict";

/** Calls one command of the program and gives its answer. */
function ask(command, values) {
  return window.__TAURI__.core.invoke(command, values || {});
}

/** A new element with a class and a text. */
function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = String(text);
  return node;
}

function byId(id) {
  return document.getElementById(id);
}

function showProblem(error) {
  const box = byId("problem");
  box.textContent = "Something went wrong: " + String(error);
  box.hidden = false;
}

function clearProblem() {
  const box = byId("problem");
  box.hidden = true;
  box.textContent = "";
}

/** "1 order" or "3 orders". */
function count(number, one, many) {
  return number + " " + (number === 1 ? one : many);
}

// ---- The screens and the list at the side.

function show(screen) {
  for (const section of document.querySelectorAll("main > section")) {
    section.classList.toggle("on", section.id === screen);
  }
  for (const button of document.querySelectorAll("#nav button")) {
    button.classList.toggle("on", button.dataset.screen === screen);
  }
  clearProblem();
  if (screen === "order") loadOrder();
  if (screen === "eaten") loadEaten();
  if (screen === "import") {
    loadShops();
    loadGmail();
  }
}

for (const button of document.querySelectorAll("#nav button")) {
  button.addEventListener("click", () => show(button.dataset.screen));
}

// ---- Next order.

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "Nov 23" for a day of the year of `asOf`, "Oct 2023" for a day of another year. Both
 *  are days as the program writes them, 2026-11-23; no clock and no time zone is read. */
function shortDay(day, asOf) {
  const parts = String(day).split("-");
  const month = MONTHS[Number(parts[1]) - 1];
  if (parts.length !== 3 || !month) return String(day);
  return parts[0] === String(asOf).slice(0, 4) ? month + " " + Number(parts[2]) : month + " " + parts[0];
}

/** Which rows the person ticked or unticked, by list and name: the choice stays when the
 *  screen is drawn again after an addition. */
const orderTicks = new Map();

function tickBox(key, byDefault, label) {
  const box = el("input");
  box.type = "checkbox";
  box.checked = orderTicks.has(key) ? orderTicks.get(key) : byDefault;
  box.setAttribute("aria-label", label);
  box.dataset.line = label;
  box.addEventListener("change", () => orderTicks.set(key, box.checked));
  return box;
}

function nameCell(name, detail) {
  const cell = el("div");
  cell.append(el("div", "n", name));
  if (detail) cell.append(el("div", "m", detail));
  return cell;
}

function fullName(row) {
  return row.size ? row.name + " (" + row.size + ")" : row.name;
}

function renderOrderRows(id, rows, ticked, view, none) {
  const list = byId(id);
  list.replaceChildren();
  if (rows.length === 0) {
    list.append(el("p", "none", none));
    return;
  }
  const head = el("div", "row head");
  head.append(el("span"), el("span", "", "Item"), el("span", "num recent", "In last " + view.recent_orders),
    el("span", "num last", "Last bought"), el("span", "num", "Qty"));
  list.append(head);
  for (const row of rows) {
    const line = el("div", "row");
    const label = row.quantity + " x " + fullName(row);
    line.append(tickBox(id + "\n" + fullName(row), ticked, label), nameCell(row.name, row.size),
      el("span", "num recent", row.in_recent), el("span", "num last", shortDay(row.last_bought, view.as_of)),
      el("span", "num", row.quantity));
    list.append(line);
  }
}

function renderRemember(view) {
  const list = byId("order-remember");
  list.replaceChildren();
  if (view.remember.length === 0) {
    list.append(el("p", "none", "Nothing to remember today."));
    return;
  }
  for (const row of view.remember) {
    const line = el("div", "row");
    const detail = (row.size ? row.size + " \u00b7 " : "") + count(row.orders, "order", "orders");
    line.append(tickBox("order-remember\n" + fullName(row), false, fullName(row)), nameCell(row.name, detail),
      el("span", "num recent", ""), el("span", "num last", shortDay(row.last_bought, view.as_of)), el("span", "num", ""));
    list.append(line);
  }
}

function renderAdditions(view) {
  const list = byId("order-additions");
  list.replaceChildren();
  if (view.additions.length === 0) {
    list.append(el("p", "none", "Nothing added by hand."));
    return;
  }
  for (const addition of view.additions) {
    const line = el("div", "row own");
    const off = el("button", "btn small quiet", "Take off");
    off.type = "button";
    off.addEventListener("click", () => changeOrder("drop_from_next_order", { id: addition.id }));
    line.append(tickBox("order-additions\n" + addition.id, true, addition.item),
      nameCell(addition.item, addition.reason + ", added " + shortDay(addition.added_on, view.as_of)), off);
    list.append(line);
  }
}

function renderOrder(view) {
  const sub = byId("order-sub");
  const lists = byId("order-lists");
  if (view.orders === 0 && view.additions.length === 0) {
    lists.hidden = true;
    sub.textContent = "No grocery order yet. When your receipts are read, what your next order most likely holds is listed here. ";
    const go = el("button", "btn small", "Get your receipts");
    go.type = "button";
    go.addEventListener("click", () => show("import"));
    sub.append(go);
    return;
  }
  sub.textContent = "What your next grocery order most likely holds, from your " + count(view.orders, "order", "orders") + ".";
  renderOrderRows("order-essentials", view.essentials, true, view, "No product is in a quarter of your latest orders yet.");
  renderOrderRows("order-extras", view.extras, false, view, "No extras yet.");
  renderRemember(view);
  renderAdditions(view);
  const reason = byId("order-reason");
  if (reason.options.length === 0) {
    for (const one of view.reasons) {
      const option = el("option", "", one.phrase);
      option.value = one.value;
      reason.append(option);
    }
  }
  const stocked = byId("order-stocked");
  stocked.hidden = view.stocked.length === 0;
  stocked.textContent = "Left out, you're stocked: "
    + view.stocked.map((row) => fullName(row) + " until " + shortDay(row.until, view.as_of)).join("; ");
  lists.hidden = false;
}

async function loadOrder() {
  try {
    renderOrder(await ask("next_order"));
  } catch (error) {
    showProblem(error);
  }
}

/** Adds or takes off an item, and draws the screen that the program gives back. */
async function changeOrder(command, values) {
  clearProblem();
  try {
    renderOrder(await ask(command, values));
    return true;
  } catch (error) {
    showProblem(error);
    return false;
  }
}

byId("order-add").addEventListener("click", async () => {
  const item = byId("order-item");
  if (await changeOrder("add_to_next_order", { item: item.value, reason: byId("order-reason").value })) item.value = "";
});

/** The ticked rows as lines of text. The text is shown, so that a person can copy it by
 *  hand when the window does not let the page write to the clipboard. */
byId("order-copy").addEventListener("click", async () => {
  const lines = [];
  for (const box of document.querySelectorAll("#order-lists input[type=checkbox]")) {
    if (box.checked) lines.push(box.dataset.line);
  }
  const text = byId("order-text");
  const said = byId("order-copied");
  text.value = lines.join("\n");
  text.hidden = lines.length === 0;
  if (lines.length === 0) {
    said.textContent = "No item is ticked.";
    return;
  }
  // The text is shown and selected first: the window may never answer the page about
  // the clipboard.
  text.select();
  said.textContent = count(lines.length, "item", "items") + " below. Copy the selected text.";
  try {
    await navigator.clipboard.writeText(text.value);
    said.textContent = "Copied " + count(lines.length, "item", "items") + ".";
  } catch (error) {
    // The text below is what the person copies.
  }
});

// ---- What we eat.

function optionsText(dish) {
  const parts = [];
  if (dish.usually.length) parts.push("usually " + dish.usually.join(", "));
  if (dish.sometimes.length) parts.push("sometimes " + dish.sometimes.join(", "));
  return parts.join("; ");
}

function renderEaten(view) {
  const sub = byId("eaten-sub");
  const list = byId("eaten-list");
  list.replaceChildren();
  if (view.all_dishes === 0) {
    sub.textContent = "No restaurant order yet.";
    const none = el("p", "none", "When your receipts are read, the dishes that you order most are listed here. ");
    const go = el("button", "btn small", "Get your receipts");
    go.type = "button";
    go.addEventListener("click", () => show("import"));
    none.append(go);
    list.append(none);
    return;
  }
  let text = view.all_dishes + " dishes in your restaurant orders, " + view.on_five_orders_or_more + " of them on five orders or more.";
  if (view.drinks_left_out > 0) text += " " + view.drinks_left_out + " drinks are left out.";
  sub.textContent = text;

  const head = el("div", "row head");
  head.append(el("span", "", "Dish"), el("span", "opt", "Usually"), el("span", "num", "Orders"),
    el("span", "num places", "Places"), el("span", "num", "Price"), el("span", "num last", "Last"));
  list.append(head);
  for (const dish of view.dishes) {
    const row = el("div", "row");
    const name = el("span", "n", dish.name);
    if (dish.recipe) {
      const tag = el("span", "tag", "recipe");
      tag.title = dish.recipe;
      name.append(tag);
    }
    row.append(name, el("span", "m opt", optionsText(dish)), el("span", "num", dish.orders),
      el("span", "num places", dish.places), el("span", "num", dish.price || ""), el("span", "num last", dish.last));
    list.append(row);
  }
}

async function loadEaten() {
  try {
    const drinks = byId("eaten-drinks").checked;
    renderEaten(await ask("eaten", { top: 200, drinks: drinks }));
  } catch (error) {
    showProblem(error);
  }
}

byId("eaten-drinks").addEventListener("change", loadEaten);

// ---- Get your receipts.

/** Whether an export was read: the program keeps its place for the import after an answer
 *  about a shop. The page names no file. */
let lastExport = null;
/** Whether the mail was read last by a fetch from Gmail and not from an export. */
let lastWasFetch = false;
let importing = false;
/** Whether an answer of "food" was given since the last import: its receipts wait. */
let foodAnswered = false;

function setImporting(on) {
  importing = on;
  byId("import-file").disabled = on;
  byId("import-folder").disabled = on;
  byId("shops-read").disabled = on;
  updateGmailButtons();
}

function renderImport(view) {
  const box = byId("import-result");
  box.replaceChildren();
  const lines = [];
  lines.push("Read " + view.read.toLocaleString() + (view.read === 1 ? " message" : " messages") + ". "
    + count(view.new_messages, "is", "are") + " new mail of a shop that Quartermaster knows"
    + (view.already_known > 0 ? ", and " + view.already_known + " it had already." : "."));
  const orders = view.grocery_orders + view.restaurant_orders;
  if (orders > 0) {
    lines.push("New: " + count(view.grocery_orders, "grocery order", "grocery orders") + " and "
      + count(view.restaurant_orders, "restaurant order", "restaurant orders") + ".");
  } else if (view.waiting_for_a_shop === 0) {
    lines.push("No new order in this export.");
  }
  const unread = view.grocery_unread + view.restaurant_unread;
  if (unread > 0) {
    lines.push(count(unread, "receipt has", "receipts have") + " a form that Quartermaster does not read yet. Nothing of them is kept.");
  }
  if (view.limit_reached) {
    lines.push("This fetch read as many messages as one fetch reads. Older mail of the shops was possibly not read, and a later fetch does not go back to it. Use an export for the older mail.");
  }
  if (view.waiting_for_a_shop > 0) {
    lines.push(count(view.waiting_for_a_shop, "receipt of Square waits", "receipts of Square wait") + " for your answer below.");
  }
  for (const line of lines) box.append(el("p", "", line));
  box.hidden = false;
}

/** Runs one command that reads mail, an import or a fetch, with the count of messages
 *  while it runs. Gives the view of what it found, or nothing when it failed. */
async function readMail(command, what) {
  if (importing) return null;
  clearProblem();
  setImporting(true);
  const status = byId("import-status");
  status.hidden = false;
  status.textContent = what + ". A large mailbox takes some minutes.";
  byId("import-result").hidden = true;
  const timer = setInterval(async () => {
    try {
      const read = await ask("import_progress");
      if (importing) status.textContent = what + ": " + read.toLocaleString() + " messages so far. A large mailbox takes some minutes.";
    } catch (error) {
      // The count is a help only; the command says what went wrong.
    }
  }, 700);
  let view = null;
  try {
    view = await ask(command);
    renderImport(view);
    foodAnswered = false;
    lastWasFetch = command !== "import_takeout";
  } catch (error) {
    showProblem(error);
  } finally {
    status.hidden = true;
    clearInterval(timer);
    setImporting(false);
    await loadShops();
  }
  return view;
}

async function runImport(name) {
  const view = await readMail("import_takeout", "Reading your mail");
  if (view) lastExport = name;
}

async function chooseAndImport(folder) {
  if (importing) return;
  clearProblem();
  try {
    const path = await ask("choose_export", { folder: folder });
    if (path) await runImport(path);
  } catch (error) {
    showProblem(error);
  }
}

byId("import-file").addEventListener("click", () => chooseAndImport(false));
byId("import-folder").addEventListener("click", () => chooseAndImport(true));
byId("shops-read").addEventListener("click", () => {
  if (lastWasFetch) fetchGmail("gmail_fetch_again");
  else if (lastExport) runImport(lastExport);
});

function renderShops(view) {
  const box = byId("shops");
  const list = byId("shops-list");
  list.replaceChildren();
  if (view.waiting.length === 0) {
    box.hidden = true;
    return;
  }
  for (const name of view.waiting) {
    const row = el("div", "row");
    const food = el("button", "btn small", "Sells food");
    const other = el("button", "btn small quiet", "Not food");
    food.type = "button";
    other.type = "button";
    food.addEventListener("click", () => answerShop(name, true));
    other.addEventListener("click", () => answerShop(name, false));
    row.append(el("span", "n", name), food, other);
    list.append(row);
  }
  box.hidden = false;
}

async function answerShop(name, food) {
  clearProblem();
  try {
    const view = await ask("choose_shop", { name: name, food: food });
    if (food) foodAnswered = true;
    renderShops(view);
    updateReadButton(view);
  } catch (error) {
    showProblem(error);
  }
}

function updateReadButton(view) {
  const ready = foodAnswered && (lastExport !== null || lastWasFetch) && view.waiting.length === 0;
  byId("shops-after").hidden = !ready;
}

async function loadShops() {
  try {
    const view = await ask("shops");
    if (importing) return;
    renderShops(view);
    updateReadButton(view);
  } catch (error) {
    showProblem(error);
  }
}

// ---- Advanced: fetch from Gmail (ADR 0034). The page gives the client secret to the
// program one time and never gets it back. It knows whether a client and a sign-in are
// stored, and the client ID.

/** What the program said last of the fetch from Gmail. */
let gmailView = null;

function updateGmailButtons() {
  const understood = byId("gmail-understood").checked;
  if (!understood) {
    // What was typed does not stay in a field that the person cannot see into.
    byId("gmail-client-id").value = "";
    byId("gmail-client-secret").value = "";
  }
  byId("gmail-client-id").disabled = !understood;
  byId("gmail-client-secret").disabled = !understood;
  byId("gmail-save").disabled = !understood || importing;
  const ready = gmailView !== null && gmailView.client_stored && gmailView.signed_in;
  byId("gmail-fetch").disabled = !ready || importing;
}

function renderGmail(view) {
  gmailView = view;
  const parts = [];
  if (view.client_stored) {
    parts.push("An OAuth client is stored: " + view.client_id + ".");
    parts.push(view.signed_in
      ? "A sign-in to Google is stored."
      : "No sign-in to Google is stored yet. This version cannot sign in: put the file gmail-token.json that `qm gmail login` made into the data folder of the program, and open this screen again.");
  } else {
    parts.push("No OAuth client is stored.");
  }
  byId("gmail-state").textContent = parts.join(" ");
  updateGmailButtons();
}

async function loadGmail() {
  try {
    renderGmail(await ask("gmail"));
    return true;
  } catch (error) {
    showProblem(error);
    return false;
  }
}

async function saveGmailClient() {
  clearProblem();
  const secret = byId("gmail-client-secret");
  try {
    const view = await ask("gmail_save_client", {
      clientId: byId("gmail-client-id").value,
      clientSecret: secret.value,
      understood: byId("gmail-understood").checked,
    });
    byId("gmail-client-id").value = "";
    renderGmail(view);
  } catch (error) {
    showProblem(error);
  } finally {
    // The secret does not stay in the page, also when the program refused it.
    secret.value = "";
  }
}

async function fetchGmail(command) {
  const view = await readMail(command, "Reading your new mail from Gmail");
  if (view) {
    loadOrder();
    loadEaten();
  }
}

byId("gmail-understood").addEventListener("change", updateGmailButtons);
byId("gmail-save").addEventListener("click", saveGmailClient);
byId("gmail-fetch").addEventListener("click", () => fetchGmail("gmail_fetch"));

/** When the window opens: the dishes, and a fetch when an OAuth client and a sign-in are
 *  stored. With no sign-in the window opens no connection by itself. */
async function start() {
  await loadOrder();
  if (await loadGmail() && gmailView.client_stored && gmailView.signed_in) await fetchGmail("gmail_fetch");
}

start();
