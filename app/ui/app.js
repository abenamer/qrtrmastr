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
  if (screen === "recipes") loadRecipes();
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

// ---- Recipes (ADR 0036). The person finds a recipe in their browser and pastes its
// address beside a meal. The program reads the page; the page of the window gets the title
// and the ingredient lines as texts, and shows them as texts.

/** Copies words to the clipboard, and says so beside them. */
async function copyWords(words, said) {
  said.textContent = "Select and copy: " + words;
  try {
    await navigator.clipboard.writeText(words);
    said.textContent = "Copied: " + words;
  } catch (error) {
    // The words are on the screen for a copy by hand.
  }
}

/** What a kept recipe shows. One line is there always: the title and how many things the
 *  next order does not have. The rest is behind that line, closed until the person opens
 *  it: each thing to buy, the pantry, the two costs, and each line of the page behind a
 *  click of its own. `open` shows the rest at once, as after "Keep it". */
function renderKept(box, kept, open) {
  // Drawn again after an addition: the recipe stays as open as the person left it.
  const before = box.querySelector("details.keptbox");
  const linesBefore = box.querySelector("details.all");
  box.replaceChildren();
  const whole = el("details", "keptbox");
  whole.open = open === undefined ? Boolean(before && before.open) : open;
  const missing = kept.to_buy.filter((thing) => !thing.in_next_order).length;
  const summary = el("summary", "kept");
  summary.append(el("span", "tag", "recipe kept"), el("span", "", " " + kept.title
    + (kept.makes ? ", makes " + kept.makes : "") + "."
    + (kept.to_buy.length > 0
      ? " To buy for it: " + count(kept.to_buy.length, "thing", "things") + ", "
        + (missing ? missing + " not in your next order." : "all in your next order.")
      : "")));
  whole.append(summary);
  box.append(whole);

  if (kept.to_buy.length > 0) {
    const list = el("div", "buy");
    // An addition changes the count and the row: the recipe is drawn again.
    // When the person read another page in the meantime, its answer stays in the box.
    for (const thing of kept.to_buy) {
      list.append(thingRow(thing, () => {
        if (whole.isConnected) renderKept(box, kept);
      }));
    }
    whole.append(list);
  }
  if (kept.pantry.length > 0) {
    whole.append(el("div", "m", "From the pantry, if you have none: " + kept.pantry.join(", ") + "."));
  }
  // A recipe of the pantry alone has nothing to buy and no cost at home; the price of
  // the meal ordered is said for it too.
  if (kept.to_buy.length > 0 || kept.ordered) {
    const cost = el("div", "cost");
    if (kept.to_buy.length > 0) {
      cost.append(el("div", "", kept.at_home
        ? "At home: " + kept.at_home.sum + " for " + kept.at_home.priced + " of the " + count(kept.at_home.things, "thing", "things")
          + ", each at the price that you last paid for it." + (kept.makes ? " The recipe makes " + kept.makes + "." : "")
        : "At home: no thing has a price yet."));
    }
    if (kept.ordered) {
      cost.append(el("div", "", "Ordered: about " + kept.ordered.price + " for one " + kept.ordered.dish
        + ", on " + count(kept.ordered.orders, "order", "orders") + "."));
    }
    whole.append(cost);
  }

  const all = el("details", "all");
  all.open = Boolean(linesBefore && linesBefore.open);
  all.append(el("summary", "", "The recipe: " + count(kept.lines.length, "ingredient line", "ingredient lines")));
  const lines = el("ul", "lines");
  for (const text of kept.lines) lines.append(el("li", "", text));
  all.append(lines);
  whole.append(all);
  whole.append(el("div", "m", "Paste another address to replace it."));
}

/** One thing to buy: its name and the line of the recipe, then the line of the next order
 *  that has it, or that the next order does not have it yet, with the product that was
 *  bought last and a button that adds the thing. `added` is called after an addition. */
function thingRow(thing, added) {
  const row = el("div", "line");
  const cell = nameCell(thing.thing, thing.line);
  if (thing.recipe_says) cell.append(el("div", "m", "Your swap; the recipe says " + thing.recipe_says + "."));
  row.append(cell);
  if (thing.in_next_order) {
    cell.append(el("div", "m have", "In your next order: " + thing.in_next_order + "."));
    return row;
  }
  cell.append(el("div", "m new", "Not in your next order."));
  if (thing.bought) {
    cell.append(el("div", "m", "You bought: " + thing.bought.product + ", " + thing.bought.price + ", last " + thing.bought.last + "."));
  }
  if (thing.add) {
    const add = el("button", "btn small quiet", "Add to next order");
    add.type = "button";
    add.addEventListener("click", async () => {
      clearProblem();
      // One press, one addition: the button waits for the answer.
      add.disabled = true;
      try {
        await ask("add_to_next_order", { item: thing.add, reason: "recipe" });
        thing.in_next_order = thing.add;
        added();
      } catch (error) {
        add.disabled = false;
        showProblem(error);
      }
    });
    row.append(add);
  }
  return row;
}

/** A recipe that was read: its title, each ingredient line, what looks wrong, and one
 *  question. */
function renderRead(box, dish, read, input) {
  box.replaceChildren();
  const card = el("div", "answer ok");
  card.append(el("b", "", read.title), el("span", "", (read.makes ? " \u00b7 makes " + read.makes : "")
    + " \u00b7 " + count(read.lines.length, "ingredient", "ingredients")));
  for (const doubt of read.doubts) card.append(el("div", "warnline", "This looks wrong: " + doubt));
  const list = el("ul", "ings");
  for (const line of read.lines) list.append(el("li", "", line));
  card.append(list);
  const question = el("div", "ask");
  question.append(el("span", "", "Is this the recipe you want for " + dish.name + "?"));
  const keep = el("button", "btn small", "Keep it");
  const drop = el("button", "btn small quiet", "Not this one");
  keep.type = "button";
  drop.type = "button";
  keep.addEventListener("click", async () => {
    clearProblem();
    keep.disabled = true;
    try {
      const kept = await ask("keep_recipe", { dish: dish.name });
      // The meal has this recipe now: "Not this one" on a later page comes back to it.
      dish.kept = kept;
      input.value = kept.address;
      renderKept(box, kept, true);
    } catch (error) {
      keep.disabled = false;
      showProblem(error);
    }
  });
  drop.addEventListener("click", () => {
    input.value = dish.kept ? dish.kept.address : "";
    if (dish.kept) renderKept(box, dish.kept);
    else box.replaceChildren(el("div", "m", "Nothing was kept. Paste another address for this meal."));
  });
  question.append(keep, drop);
  card.append(question);
  box.append(card);
}

function renderRecipeDish(dish, index) {
  const card = el("div", "meal");
  const top = el("div", "top");
  top.append(el("div", "n", dish.name), el("div", "num", dish.orders), el("div", "num places", dish.places),
    el("div", "num", dish.price || ""), el("div", "num last", dish.last));
  const said = el("span", "m");
  const search = el("div", "search");
  search.append(el("span", "", "Search for:"));
  for (const words of dish.search) {
    const term = el("button", "term", words);
    term.type = "button";
    term.title = "Copy";
    term.addEventListener("click", () => copyWords(words, said));
    search.append(term);
  }
  search.append(said);
  const paste = el("div", "paste");
  const input = el("input");
  input.type = "url";
  input.id = "recipe-address-" + index;
  input.placeholder = "Paste the address of a recipe page";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("aria-label", "Recipe address for " + dish.name);
  const read = el("button", "btn quiet", "Read this recipe");
  read.type = "button";
  const out = el("div");
  const run = async () => {
    const address = input.value.trim();
    if (!address || read.disabled) return;
    clearProblem();
    read.disabled = true;
    out.replaceChildren(el("div", "m", "Reading the page."));
    try {
      renderRead(out, dish, await ask("read_recipe", { dish: dish.name, address: address }), input);
    } catch (error) {
      out.replaceChildren(el("div", "answer no", String(error)));
      if (dish.kept) {
        const still = el("div");
        renderKept(still, dish.kept);
        out.append(still);
      }
    } finally {
      read.disabled = false;
    }
  };
  read.addEventListener("click", run);
  // A pasted address takes the place of what the field holds: an address that is put
  // behind another one would be read as one address of the first site.
  input.addEventListener("paste", (event) => {
    const pasted = event.clipboardData ? event.clipboardData.getData("text") : "";
    if (!pasted) return;
    event.preventDefault();
    input.value = pasted.trim();
    run();
  });
  paste.append(input, read);
  card.append(top, search, paste, out);
  if (dish.kept) {
    input.value = dish.kept.address;
    renderKept(out, dish.kept);
  }
  return card;
}

function renderRecipes(view) {
  const list = byId("recipes-list");
  list.replaceChildren();
  if (view.dishes.length === 0) {
    const none = el("p", "none", "No restaurant order yet. When your receipts are read, the meals that you order most are listed here. ");
    const go = el("button", "btn small", "Get your receipts");
    go.type = "button";
    go.addEventListener("click", () => show("import"));
    none.append(go);
    list.append(none);
    return;
  }
  const head = el("div", "head");
  head.append(el("span", "", "Meal"), el("span", "num", "Orders"), el("span", "num places", "Places"),
    el("span", "num", "Price"), el("span", "num last", "Last"));
  list.append(head);
  view.dishes.forEach((dish, index) => list.append(renderRecipeDish(dish, index)));
}

/** The meal that the person chose on "What we eat"; the Recipes screen goes to it once. */
let wantedMeal = null;

async function loadRecipes() {
  const wanted = wantedMeal;
  wantedMeal = null;
  try {
    const same = (dish) => dish.name.toLowerCase() === wanted.toLowerCase();
    let view = await ask("recipes", { top: 25 });
    // A meal further down the list than the screen shows: show the list as far as it.
    if (wanted && !view.dishes.some(same)) view = await ask("recipes", { top: 200 });
    renderRecipes(view);
    if (!wanted) return;
    const input = byId("recipe-address-" + view.dishes.findIndex(same));
    if (input) {
      input.scrollIntoView({ block: "center" });
      input.focus();
    }
  } catch (error) {
    showProblem(error);
  }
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
      // To the Recipes screen, at this meal: its recipe when one is kept, else the field.
      const tag = el("button", "tag", "recipe");
      tag.type = "button";
      tag.title = dish.recipe;
      tag.setAttribute("aria-label", "Recipe for " + dish.name);
      tag.addEventListener("click", () => {
        wantedMeal = dish.name;
        show("recipes");
      });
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
