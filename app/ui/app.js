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
  if (screen === "eaten") loadEaten();
  if (screen === "import") loadShops();
}

for (const button of document.querySelectorAll("#nav button")) {
  button.addEventListener("click", () => show(button.dataset.screen));
}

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
let importing = false;
/** Whether an answer of "food" was given since the last import: its receipts wait. */
let foodAnswered = false;

function setImporting(on) {
  importing = on;
  byId("import-file").disabled = on;
  byId("import-folder").disabled = on;
  byId("shops-read").disabled = on;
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
  if (view.waiting_for_a_shop > 0) {
    lines.push(count(view.waiting_for_a_shop, "receipt of Square waits", "receipts of Square wait") + " for your answer below.");
  }
  for (const line of lines) box.append(el("p", "", line));
  box.hidden = false;
}

async function runImport(name) {
  if (importing) return;
  clearProblem();
  setImporting(true);
  const status = byId("import-status");
  status.hidden = false;
  status.textContent = "Reading your mail. A large export takes some minutes.";
  byId("import-result").hidden = true;
  const timer = setInterval(async () => {
    try {
      const read = await ask("import_progress");
      if (importing) status.textContent = "Reading your mail: " + read.toLocaleString() + " messages so far. A large export takes some minutes.";
    } catch (error) {
      // The count is a help only; the import says what went wrong.
    }
  }, 700);
  try {
    const view = await ask("import_takeout");
    lastExport = name;
    foodAnswered = false;
    renderImport(view);
    status.hidden = true;
  } catch (error) {
    status.hidden = true;
    showProblem(error);
  } finally {
    clearInterval(timer);
    setImporting(false);
    await loadShops();
  }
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
  if (lastExport) runImport(lastExport);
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
  const ready = foodAnswered && lastExport !== null && view.waiting.length === 0;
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

loadEaten();
