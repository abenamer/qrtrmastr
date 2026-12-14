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
  if (screen === "order") {
    loadOrder();
    // The lines were laid out while the screen was not shown, without the room of its scroll bar.
    layYourOrderAgain();
  }
  if (screen === "home") loadHome();
  if (screen === "eaten") loadEaten();
  if (screen === "recipes") openRecipes();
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

function tickBox(name, byDefault, label) {
  // A name that two grocers have is two rows: the tick is of the grocer of the screen.
  const key = (orderView ? orderView.grocer : "") + "\n" + name;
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

/** The question below a row whose tick is off and that has no reason yet: "Why?" and the
 *  reasons of the program. It never stops another control. "We're away" asks for the days
 *  first. */
function whyLine(row, view) {
  const why = el("div", "why");
  why.append(el("span", "", "Why?"));
  for (const reason of view.leave_out_reasons) {
    const pick = el("button", "", reason.phrase);
    pick.type = "button";
    pick.addEventListener("click", () => {
      // The days are asked one time for a trip: not again while the program has days
      // that are not over.
      if (reason.value === "away" && view.away === null) {
        askDaysAway(view, row.product);
        return;
      }
      changing.delete(row.product);
      changeOrder("say_why_left_out", { product: row.product, reason: reason.value });
    });
    why.append(pick);
  }
  return why;
}

/** The rows whose reason the person asked to change: each shows the question again until
 *  a reason is chosen. Each row has its own answer. */
const changing = new Set();
/** The view that the screen was drawn from last, to draw it again for a row that changes. */
let orderView = null;

/** The reason of a row below its name, with "change" to choose another one. */
function saidLine(row) {
  const said = el("div", "said", row.left_out.phrase + " \u00b7 ");
  const change = el("button", "link", "change");
  change.type = "button";
  change.setAttribute("aria-label", "Change the reason: " + row.name);
  change.addEventListener("click", () => {
    changing.add(row.product);
    if (orderView) renderOrder(orderView);
  });
  said.append(change);
  return said;
}

/** The tick of a row that the program ticked. The program keeps what the person did: a tick
 *  that is taken off is stored at once, with its reason when the person gives one. */
function suggestedTick(row, label) {
  const box = el("input");
  box.type = "checkbox";
  box.checked = row.left_out === null;
  box.setAttribute("aria-label", label);
  box.dataset.line = label;
  box.addEventListener("change", async () => {
    box.disabled = true;
    const command = box.checked ? "put_back_on_next_order" : "leave_out_of_next_order";
    changing.delete(row.product);
    // When the program refuses, the row is as it was.
    if (!(await changeOrder(command, { product: row.product }))) {
      box.checked = !box.checked;
      box.disabled = false;
      // The tick is as it was: "Your order" too.
      lastTick = null;
      byId("order-changed").textContent = "";
      renderYourOrder();
    }
  });
  return box;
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
    // The second product of a pair (ADR 0042): a row directly below the first, with "or".
    const other = row.pair_of !== null && row.pair_of !== undefined;
    const line = el("div", other ? "row other" : "row");
    const label = row.quantity + " x " + fullName(row);
    // An essential has the tick of the program, and an extra the tick of the person. Each
    // asks why when the person takes the tick off.
    const box = ticked ? suggestedTick(row, label) : tickBox(id + "\n" + fullName(row), ticked, label);
    if (!ticked) {
      box.addEventListener("change", () => {
        changing.delete(row.product);
        // The page keeps the tick of an extra; the program keeps the answer.
        if (!box.checked) changeOrder("leave_out_of_next_order", { product: row.product });
        else if (row.left_out !== null) changeOrder("put_back_on_next_order", { product: row.product });
      });
    }
    // What the page gives back for "I'm ready to order": the list and the product.
    box.dataset.list = id === "order-essentials" ? "essentials" : "extras";
    box.dataset.key = row.product;
    box.dataset.order = row.line;
    const name = nameCell(row.name, row.size);
    if (other) name.prepend(el("span", "or", "or"));
    line.append(box, name,
      el("span", "num recent", row.in_recent), el("span", "num last", shortDay(row.last_bought, view.as_of)),
      el("span", "num", row.quantity));
    if (row.left_out !== null) {
      // With the other one of its pair in the order, a tick that is off asks no "Why?".
      // A reason that the row has already is shown, with "change", as on any row.
      if (row.pair_ordered && row.left_out.value === null && !changing.has(row.product)) {
        line.append(el("div", "said", "The other one of the pair is in your order."));
      } else {
        const asks = row.left_out.value === null || changing.has(row.product);
        line.append(asks ? whyLine(row, view) : saidLine(row));
      }
    }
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
    const box = tickBox("order-remember\n" + fullName(row), false, fullName(row));
    box.dataset.list = "remember";
    box.dataset.key = row.product;
    box.dataset.order = row.line;
    line.append(box, nameCell(row.name, detail),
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
    const box = tickBox("order-additions\n" + addition.id, true, addition.item);
    box.dataset.list = "additions";
    box.dataset.key = addition.id;
    box.dataset.order = addition.line;
    line.append(box,
      nameCell(addition.item, addition.reason + ", added " + shortDay(addition.added_on, view.as_of)), off);
    list.append(line);
  }
}

/** The tabs of a screen, one for each grocer (ADR 0041). A click opens the tab in the
 *  program and loads the screen again: each part of the screen is of that grocer then. */
function renderTabs(id, view, load) {
  const bar = byId(id);
  bar.replaceChildren();
  for (const tab of view.grocers) {
    const button = el("button", "tab", tab.label);
    button.type = "button";
    button.setAttribute("role", "tab");
    button.setAttribute("aria-selected", String(tab.open));
    // A space before the mark: the name of the button is read as two parts.
    if (tab.waiting) button.append(" ", el("span", "mark", "waiting for a receipt"));
    button.addEventListener("click", async () => {
      clearProblem();
      try {
        // A click on the open tab loads its screen again.
        if (!tab.open) {
          tabOpenings += 1;
          await ask("show_grocer", { grocer: tab.key });
          // What the page said about a list, and the words of a search, are of the tab
          // that was open.
          byId("order-copied").textContent = "";
          byId("home-find").value = "";
        }
        await load();
        const open = bar.querySelector('[aria-selected="true"]');
        if (open) open.focus();
      } catch (error) {
        showProblem(error);
      }
    });
    bar.append(button);
  }
}

function renderOrder(view) {
  // What the person did last is of one grocer: the tab of another one starts with none.
  if (orderView && orderView.grocer !== view.grocer) {
    lastTick = null;
    byId("order-changed").textContent = "";
  }
  orderView = view;
  const sub = byId("order-sub");
  const lists = byId("order-lists");
  renderTabs("order-tabs", view, loadOrder);
  if (view.orders === 0 && view.additions.length === 0) {
    lists.hidden = true;
    sub.textContent = "No order from " + view.grocer + " yet. When your receipts are read, what your next order there most likely holds is listed here. ";
    const go = el("button", "btn small", "Get your receipts");
    go.type = "button";
    go.addEventListener("click", () => show("import"));
    sub.append(go);
    return;
  }
  sub.textContent = "What your next order from " + view.grocer + " most likely holds, from your "
    + count(view.orders, "order", "orders") + " there.";
  renderSync(view);
  renderPlaced(view);
  renderDifferences(view);
  renderAway(view);
  renderOrderRows("order-essentials", view.essentials, true, view, "No product is in a quarter of your latest orders from " + view.grocer + " yet.");
  renderOrderRows("order-extras", view.extras, false, view, "No extras yet.");
  renderRemember(view);
  renderAdditions(view);
  // After the rows are drawn: the rows of a list that holds the screen cannot change.
  renderOrdered(view);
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

// ---- The line of the sync.

/** "5 days ago", "1 day ago", "today". */
function daysAgo(days) {
  return days === 0 ? "today" : count(days, "day", "days") + " ago";
}

/** Whether "Read new receipts" starts the fetch from Gmail; else it shows the steps of the
 *  export. The program says which. */
let syncCanFetch = false;

/** What the program says when the receipts were not read today: how long ago the window
 *  was opened and the receipts were read. It stops no control. */
function renderSync(view) {
  const bar = byId("order-sync");
  bar.hidden = view.sync === null;
  if (view.sync === null) return;
  syncCanFetch = view.sync.can_fetch;
  const parts = [];
  if (view.sync.opened_days_ago !== null) parts.push("Last opened " + daysAgo(view.sync.opened_days_ago));
  parts.push(view.sync.read_days_ago === null
    ? "your receipts were not read yet"
    : "receipts last read " + daysAgo(view.sync.read_days_ago));
  const text = parts.join(" \u00b7 ");
  byId("order-sync-text").textContent = text.charAt(0).toUpperCase() + text.slice(1) + ". The lists may be out of date.";
}

byId("order-sync-go").addEventListener("click", () => {
  const fetch = syncCanFetch;
  show("import");
  if (fetch) fetchGmail("gmail_fetch");
});

// ---- The days away.

/** The view that the line of the days away and the dialog were drawn from. */
let awayView = null;
/** The product whose row asked for the days, when "We're away" was chosen there. */
let awayFor = null;

/** "Dec 20" for a day of the year of `asOf`, "Jan 2, 2027" for a day of another year: a
 *  trip can go over the end of a year, and its last day is a day and not only a month. */
function awayDay(day, asOf) {
  const parts = String(day).split("-");
  const month = MONTHS[Number(parts[1]) - 1];
  if (parts.length !== 3 || !month) return String(day);
  const short = month + " " + Number(parts[2]);
  return parts[0] === String(asOf).slice(0, 4) ? short : short + ", " + parts[0];
}

/** "Away Dec 20 – Jan 2, 2027", with the controls to change the days and to say "I'm back". */
function renderAway(view) {
  awayView = view;
  const bar = byId("order-away");
  bar.hidden = view.away === null;
  if (view.away === null) return;
  byId("order-away-text").textContent = "Away " + awayDay(view.away.first, view.as_of)
    + (view.away.last === null ? " until you say you're back" : " \u2013 " + awayDay(view.away.last, view.as_of));
  byId("order-away-back").hidden = !view.away.today;
}

/** Opens the dialog for the days away, with the days that the program has, else today. */
function askDaysAway(view, product) {
  awayFor = product;
  const away = view.away;
  byId("away-from").value = away ? away.first : view.as_of;
  byId("away-to").value = away && away.last ? away.last : "";
  byId("away-open").checked = Boolean(away) && away.last === null;
  byId("away-to").disabled = byId("away-open").checked;
  byId("away-said").textContent = "";
  // The dialog keeps the value of its last close; the Escape key sets none.
  byId("away").returnValue = "";
  byId("away").showModal();
}

byId("away-open").addEventListener("change", () => {
  byId("away-to").disabled = byId("away-open").checked;
});

// Days that the program would refuse are said in the dialog, which stays open with what
// the person typed.
byId("away").querySelector("form").addEventListener("submit", (event) => {
  if (!event.submitter || event.submitter.value !== "ok") return;
  const from = byId("away-from").value;
  const to = byId("away-open").checked ? "" : byId("away-to").value;
  let problem = "";
  if (from === "") problem = "Give the first day.";
  else if (to !== "" && to < from) problem = "The last day is before the first day.";
  byId("away-said").textContent = problem;
  if (problem !== "") event.preventDefault();
});

byId("away").addEventListener("close", async () => {
  const product = awayFor;
  awayFor = null;
  // Cancel, or the Escape key: nothing is stored, and the question stays below the row.
  if (byId("away").returnValue !== "ok") return;
  const open = byId("away-open").checked;
  const days = { first: byId("away-from").value, last: open || byId("away-to").value === "" ? null : byId("away-to").value };
  if (!(await changeOrder("set_days_away", days))) return;
  if (product !== null) {
    changing.delete(product);
    await changeOrder("say_why_left_out", { product, reason: "away" });
  }
});

byId("order-away-change").addEventListener("click", () => {
  if (awayView) askDaysAway(awayView, null);
});

byId("order-away-back").addEventListener("click", () => changeOrder("back_from_away"));

/** How many times a tab was opened. An answer that was asked for before the last one is
 *  of the grocer of the tab that was open then, and is not drawn. */
let tabOpenings = 0;

async function loadOrder() {
  const asked = tabOpenings;
  try {
    const view = await ask("next_order");
    if (asked === tabOpenings) renderOrder(view);
  } catch (error) {
    showProblem(error);
  }
}

/** Adds or takes off an item, and draws the screen that the program gives back. */
async function changeOrder(command, values) {
  clearProblem();
  const asked = tabOpenings;
  try {
    const view = await ask(command, values);
    // A tab was opened while the program worked: the screen of that tab is loaded.
    if (asked === tabOpenings) renderOrder(view);
    else await loadOrder();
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

// ---- An order list and its receipt (ADR 0039).

/** The order list that the question of this moment is about. */
let placedList = null;

/** "Did you place the order?" for an order list that has no receipt after a sync. */
function renderPlaced(view) {
  const bar = byId("order-placed");
  const question = view.placed_question;
  bar.hidden = question === null;
  placedList = question === null ? null : question.list;
  if (question === null) return;
  byId("order-placed-text").textContent = "You marked a list as ordered on " + awayDay(question.saved_on, view.as_of)
    + ". No receipt for it has been found. Did you place the order?";
}

byId("order-placed-yes").addEventListener("click", () => {
  if (placedList !== null) changeOrder("order_is_still_coming", { list: placedList });
});

byId("order-placed-no").addEventListener("click", () => {
  if (placedList !== null) changeOrder("order_was_not_placed", { list: placedList });
});

/** The rows of the differences whose answer the person asked to change. */
const reanswering = new Set();
/** The rows whose purchase the person asked to change, and the rows that show the list of
 *  "I bought something else" (ADR 0042). */
const askingAgain = new Set();
const picking = new Set();

/** The lines that were on an order list and not on its receipt: two answers for each, then
 *  "Add to next order". The program adds nothing by itself. The lines stay until the person
 *  puts them away, and they stop no other control. */
function renderDifferences(view) {
  const box = byId("order-differences");
  box.replaceChildren();
  for (const order of view.differences) {
    // A line that was bought as another item is not one that the receipt does not have.
    const missing = order.lines.filter((line) => !line.bought_instead).length;
    box.append(el("h2", "", "Your order of " + awayDay(order.saved_on, view.as_of) + ": "
      + (missing === 0 ? "each item of your list was bought, some as another item"
        : count(missing, "item was", "items were") + " on your list and not on the receipt")));
    // With no line to show, there is no list to see.
    if (order.all_lines.length > 0) {
      const seeAll = el("p", "status");
      const see = el("button", "link", "See the list");
      see.type = "button";
      see.addEventListener("click", () => seeList(order.title, order.all_lines, null));
      seeAll.append(see);
      box.append(seeAll);
    }
    const card = el("div", "card due");
    for (const line of order.lines) {
      const key = order.list + "/" + line.line_no;
      const row = el("div", "row diff");
      row.append(nameCell(line.text, null));
      const said = el("div", "why");
      const answer = (value) => {
        reanswering.delete(key);
        changeOrder("answer_not_bought", { list: order.list, line: line.line_no, answer: value });
      };
      const control = (text, className, act) => {
        const button = el("button", className, text);
        button.type = "button";
        button.addEventListener("click", act);
        return button;
      };
      const again = () => { if (orderView) renderOrder(orderView); };
      // "Did you buy A instead?" (ADR 0042): for a purchase that the program found close,
      // or, after "change", for the purchase that the line was bought by.
      const asked = askingAgain.has(key) ? line.bought_instead : (line.bought_instead ? null : line.question);
      if (asked && !picking.has(key)) {
        said.append(el("span", "", "Did you buy " + asked.name + " instead?"));
        said.append(control("Yes", "", () => {
          // After "change", a "Yes" leaves the answer as it is.
          if (askingAgain.delete(key)) again();
          else changeOrder("answer_bought_instead", { list: order.list, line: line.line_no, product: asked.product, answer: "yes" });
        }));
        said.append(control("No", "", () => {
          askingAgain.delete(key);
          changeOrder("answer_bought_instead", { list: order.list, line: line.line_no, product: asked.product, answer: "no" });
        }));
      } else if (line.bought_instead) {
        said.append(el("span", "", "Bought as " + line.bought_instead.name + " \u00b7 "));
        const change = control("change", "link", () => { askingAgain.add(key); again(); });
        change.setAttribute("aria-label", "Change what was bought: " + line.text);
        said.append(change);
      } else if (picking.has(key)) {
        // "I bought something else": each purchase of the receipt that was on no line.
        said.append(el("span", "", "What did you buy?"));
        for (const purchase of order.unlisted) {
          said.append(control(purchase.name, "", () => {
            picking.delete(key);
            reanswering.delete(key);
            changeOrder("pick_bought_instead", { list: order.list, line: line.line_no, product: purchase.product });
          }));
        }
        said.append(control("None of these", "link", () => { picking.delete(key); again(); }));
      } else if (line.answer === null || reanswering.has(key)) {
        for (const [value, phrase] of [["forgot", "I forgot"], ["shop-did-not-have-it", "The shop didn't have it"]]) {
          said.append(control(phrase, "", () => answer(value)));
        }
        if (line.can_pick && order.unlisted.length > 0) {
          said.append(control("I bought something else", "", () => { picking.add(key); again(); }));
        }
      } else {
        said.append(el("span", "", line.answer.phrase + " \u00b7 "));
        const change = el("button", "link", "change");
        change.type = "button";
        change.setAttribute("aria-label", "Change the answer: " + line.text);
        change.addEventListener("click", () => {
          reanswering.add(key);
          if (orderView) renderOrder(orderView);
        });
        said.append(change);
        if (line.in_next_order === "essential") said.append(el("span", "", " \u00b7 already an essential of your next order"));
        else if (line.in_next_order === "added") said.append(el("span", "", " \u00b7 added to your next order"));
        else {
          const add = el("button", "", "Add to next order");
          add.type = "button";
          // While an order list holds the screen, the next order takes no addition.
          add.disabled = view.order_list !== null;
          if (add.disabled) add.title = "The next order is marked as ordered.";
          add.addEventListener("click", () => changeOrder("add_not_bought_to_next_order", { list: order.list, line: line.line_no }));
          said.append(add);
        }
      }
      row.append(said);
      card.append(row);
    }
    box.append(card);
    const actions = el("div", "actions");
    const done = el("button", "btn small quiet", "Done with this order");
    done.type = "button";
    done.addEventListener("click", () => changeOrder("done_with_order", { list: order.list }));
    actions.append(done);
    box.append(actions);
  }
}

// ---- The modal of an order list (ADR 0040).

/** The order list that the modal is open for, when it waits; `null` for a list that has its
 *  receipt, which cannot be marked as an order that never happened. */
let seenList = null;

/** Opens the modal with the lines of one order list, in the order in which the list was
 *  stored. `lines` have a text and whether the receipt does not have them. `waiting` is the
 *  number of a list that waits, or `null`. */
function seeList(title, lines, waiting) {
  seenList = waiting;
  byId("order-seen-title").textContent = title;
  byId("order-seen-count").textContent = count(lines.length, "item", "items") + ", in the order of your list";
  const list = byId("order-seen-lines");
  list.replaceChildren();
  for (const line of lines) {
    const item = el("li", "", line.text);
    if (line.not_on_receipt) item.append(el("span", "low", " \u00b7 not on the receipt"));
    list.append(item);
  }
  byId("order-seen-note").textContent = waiting === null ? "The receipt for this order was read." : "Waiting for its receipt.";
  byId("order-seen-never").hidden = waiting === null;
  byId("order-seen-actions").hidden = false;
  byId("order-seen-confirm").hidden = true;
  byId("order-seen").showModal();
}

byId("order-seen-close").addEventListener("click", () => byId("order-seen").close());

// "This order never happened" asks one time before it changes anything.
byId("order-seen-never").addEventListener("click", () => {
  byId("order-seen-actions").hidden = true;
  byId("order-seen-confirm").hidden = false;
});

byId("order-seen-keep").addEventListener("click", () => {
  byId("order-seen-actions").hidden = false;
  byId("order-seen-confirm").hidden = true;
});

byId("order-seen-yes").addEventListener("click", async () => {
  const list = seenList;
  byId("order-seen").close();
  if (list === null) return;
  if (await changeOrder("order_was_not_placed", { list })) {
    byId("order-copied").textContent = "That order is marked \"Not ordered\". It no longer waits for a receipt.";
  } else {
    // The list does not wait any more, such as after its receipt: the screen as it is now.
    await loadOrder();
    byId("order-copied").textContent = "That order no longer waits: nothing was changed. The screen shows it as it is now.";
  }
});

// ---- "I'm ready to order" (ADR 0039).

/** While an order list holds the screen: the control says "Ordered", no row and no addition
 *  can change, and two controls leave that state. The lines of the list are shown for a
 *  copy. With no such list the screen is as before. */
function renderOrdered(view) {
  const ordered = view.order_list !== null;
  const ready = byId("order-copy");
  ready.textContent = ordered ? "Ordered" : "I'm ready to order from " + view.grocer;
  ready.disabled = ordered;
  byId("order-change").hidden = !ordered;
  byId("order-another").hidden = !ordered;
  byId("order-hint").hidden = !ordered;
  // One line for each order that waits for its receipt, also for one that no longer holds
  // the screen: the person sees why rows are locked and what the program waits for.
  const waiting = byId("order-waiting");
  waiting.replaceChildren();
  waiting.hidden = view.waiting_orders.length === 0;
  for (const order of view.waiting_orders) {
    const line = el("p", "awaybar");
    line.append(el("span", "", order.sentence + "."));
    const see = el("button", "link", "See the list");
    see.type = "button";
    see.addEventListener("click", () => seeList(order.title, order.lines.map((text) => ({ text, not_on_receipt: false })), order.list));
    line.append(see);
    waiting.append(line);
  }
  for (const id of ["order-essentials", "order-extras", "order-remember", "order-additions"]) {
    const list = byId(id);
    list.classList.toggle("ordered", ordered);
    for (const control of list.querySelectorAll("input, button")) {
      // A reason is an answer and no change of the list: "Why?" stays in use.
      if (ordered && !control.closest(".why, .said")) control.disabled = true;
    }
  }
  for (const id of ["order-item", "order-reason", "order-add"]) byId(id).disabled = ordered;
  renderYourOrder();
}

/** The lines of "Your order" as they are on the screen now, and what the person did last:
 *  the line that a tick added lights up, and one sentence says what changed. */
let yourOrderLines = null;
let lastTick = null;

/** "Your order" (ADR 0043): each ticked row as one line of text, in a part of the screen
 *  that stays in view while the lists scroll, so that the person sees each tick at once and
 *  sees the order before they say that they are ready. The lines are the ones of the
 *  program: a row has the line that its order list then gets. While an order list holds
 *  the screen, the lines are the ones of that list. The text can be selected and copied; a
 *  copy stores nothing. */
function renderYourOrder() {
  if (!orderView) return;
  const ordered = orderView.order_list !== null;
  let lines = [];
  if (ordered) {
    lines = orderView.order_list.lines;
  } else {
    // A row that the page has two times is one line, as in the list that is stored.
    const seen = new Set();
    for (const box of document.querySelectorAll("#order-lists input[type=checkbox]")) {
      if (!box.checked || !box.dataset.list) continue;
      const row = box.dataset.list + "\n" + box.dataset.key;
      if (seen.has(row)) continue;
      seen.add(row);
      if (box.dataset.order) lines.push(box.dataset.order);
    }
  }
  byId("order-yours-title").textContent = (ordered ? "Your order, as you marked it: " : "Your order: ")
    + count(lines.length, "item", "items");
  byId("order-none").hidden = lines.length > 0;
  byId("order-text-actions").hidden = lines.length === 0;
  // The screen is drawn again when the program answers a tick: the same lines are left as
  // they are, so that the light of a new line is not started a second time.
  const text = lines.join("\n");
  if (text === yourOrderLines) return;
  yourOrderLines = text;
  byId("order-text-copied").textContent = "";
  const list = byId("order-text");
  list.hidden = lines.length === 0;
  // Each line has its indent and its height before the page draws it.
  const items = lines.map((line) => el("li", lastTick && lastTick.added && lastTick.line === line ? "fresh" : "", line));
  list.replaceChildren(...items);
  layYourOrder(items);
  const fresh = list.querySelector("li.fresh");
  if (fresh) fresh.scrollIntoView({ block: "nearest" });
  // The light is for the tick that the person made, one time.
  lastTick = null;
}

/** The text of "Your order", one line for each item. */
// The window measures its text with the library Pretext, without the page (pretext.js).
const prepared = new Map();
function preparedText(text, font, spacing) {
  const key = font + "\n" + spacing + "\n" + text;
  let made = prepared.get(key);
  if (!made) {
    made = window.pretext.prepare(text, font, spacing ? { letterSpacing: spacing } : undefined);
    prepared.set(key, made);
  }
  return made;
}
const pixels = (node, name) => Number.parseFloat(getComputedStyle(node).getPropertyValue(name)) || 0;

// The lines of "Your order". For each line the library gives three things before the line is
// on the page: the width of the part before the name, "1 x ", so that a second row starts
// below the name; and the height of the line, from its rows in the width of the column. The column
// has one width at each width of the window, and each line is laid out for it. The line stays one text: a copy by hand gives "1 x Name".
function layYourOrder(items) {
  try {
    layLines(items);
  } catch (error) {
    // A type that the library cannot measure: the lines keep the layout of the style sheet.
    for (const item of items) item.removeAttribute("style");
  }
}
function layLines(items) {
  const lib = window.pretext;
  const list = byId("order-text");
  const part = byId("order-yours");
  if (!lib || items.length === 0) return;
  const listStyle = getComputedStyle(list);
  const font = listStyle.font;
  const rowHeight = Number.parseFloat(listStyle.lineHeight);
  if (!font || !(rowHeight > 0)) return;
  const padX = pixels(list, "--line-pad-x");
  const padY = pixels(list, "--line-pad-y");
  // What is around the text of a line: the edges of the part, the bar of the scroll, the line.
  const around = pixels(part, "padding-left") + pixels(part, "padding-right") + pixels(part, "border-left-width")
    + pixels(part, "border-right-width") + (list.offsetWidth - list.clientWidth) + padX * 2;
  const room = Math.floor(pixels(part, "--widest") - around);
  if (!(room > 0)) return;
  for (const item of items) {
    const text = item.textContent;
    const at = text.indexOf(" x ");
    const name = at < 0 ? text : text.slice(at + 3);
    const lead = at < 0 ? 0
      : Math.max(0, lib.measureNaturalWidth(preparedText(text, font, 0)) - lib.measureNaturalWidth(preparedText(name, font, 0)));
    const rows = lib.measureLineStats(preparedText(name, font, 0), Math.max(1, room - lead));
    item.style.paddingLeft = (padX + lead) + "px";
    item.style.textIndent = "-" + lead + "px";
    item.style.height = (rows.lineCount * rowHeight + padY * 2) + "px";
  }
}
function layYourOrderAgain() {
  layYourOrder(Array.from(document.querySelectorAll("#order-text li")));
}

// A button or a chip with one text is as wide as that text, from the library, before the page
// draws it: its width does not wait for the page, and its text is on one row where the row
// has the room. A control with more than a text in it keeps the width of the style sheet.
const LABELLED = ".btn, .chip, .why button, button.tag";
function fitLabel(node) {
  const lib = window.pretext;
  if (!lib) return;
  const only = node.childNodes.length === 1 ? node.firstChild : null;
  if (!only || only.nodeType !== Node.TEXT_NODE || !only.data.trim()) {
    node.style.removeProperty("width");
    return;
  }
  const style = getComputedStyle(node);
  if (!style.font) return;
  let width = 0;
  try {
    width = labelWidth(only.data, style);
  } catch (error) {
    node.style.removeProperty("width");
    return;
  }
  const around = style.boxSizing === "border-box"
    ? pixels(node, "padding-left") + pixels(node, "padding-right") + pixels(node, "border-left-width") + pixels(node, "border-right-width")
    : 0;
  const next = (width + around) + "px";
  if (node.style.width !== next) node.style.width = next;
}
function labelWidth(data, style) {
  const text = style.textTransform === "uppercase" ? data.toUpperCase() : data;
  return Math.ceil(window.pretext.measureNaturalWidth(preparedText(text.trim(), style.font, Number.parseFloat(style.letterSpacing) || 0)));
}
function fitLabels(root) {
  if (root.nodeType !== Node.ELEMENT_NODE) return;
  if (root.matches(LABELLED)) fitLabel(root);
  for (const node of root.querySelectorAll(LABELLED)) fitLabel(node);
}
// The page tells of each new control and of each text that changed, before it draws.
new MutationObserver((changes) => {
  for (const change of changes) {
    const at = change.target.nodeType === Node.ELEMENT_NODE ? change.target : change.target.parentElement;
    const control = at ? at.closest(LABELLED) : null;
    if (control) fitLabel(control);
    for (const node of change.addedNodes) fitLabels(node);
  }
}).observe(document.documentElement, { childList: true, subtree: true, characterData: true });

function measureAgain() {
  fitLabels(document.documentElement);
  layYourOrderAgain();
}
// The library and the type of the window come after the first screen; a width of before is
// not right for the new type.
window.addEventListener("pretext-ready", measureAgain);
if (document.fonts && document.fonts.ready) {
  document.fonts.ready.then(() => {
    prepared.clear();
    if (window.pretext) window.pretext.clearCache();
    measureAgain();
  });
}

function yourOrderText() {
  return yourOrderLines || "";
}

/** Selects the lines of "Your order", for a person who copies by hand. */
function selectYourOrder() {
  const range = document.createRange();
  range.selectNodeContents(byId("order-text"));
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
}

// A tick that changes is in "Your order" at once, before the program answers.
byId("order-lists").addEventListener("change", (event) => {
  const box = event.target;
  if (!(box instanceof HTMLInputElement) || box.type !== "checkbox" || !box.dataset.list) return;
  lastTick = { line: box.dataset.order, added: box.checked };
  byId("order-changed").textContent = (box.checked ? "Added: " : "Taken off: ") + (box.dataset.line || box.dataset.order || "");
  renderYourOrder();
});

/** Copies the text of "Your order". It stores nothing: only "I'm ready to order" stores the
 *  list. When the window does not let the page write to the clipboard, the lines are
 *  selected, so that a person can copy them by hand. */
byId("order-text-copy").addEventListener("click", async () => {
  const said = byId("order-text-copied");
  selectYourOrder();
  said.textContent = "Copy the selected text.";
  try {
    await navigator.clipboard.writeText(yourOrderText());
    said.textContent = "Copied.";
  } catch (error) {
    // The selected lines are what the person copies.
  }
});

/** Stores the ticked rows as an order list. The page names each row by its list and its
 *  number, and the program writes the lines. The text is shown and selected, so that a
 *  person can copy it by hand when the window does not let the page write to the
 *  clipboard. */
byId("order-copy").addEventListener("click", async () => {
  const ticked = [];
  for (const box of document.querySelectorAll("#order-lists input[type=checkbox]")) {
    if (box.checked && box.dataset.list) ticked.push({ list: box.dataset.list, key: Number(box.dataset.key) });
  }
  const said = byId("order-copied");
  if (ticked.length === 0) {
    said.textContent = "No item is ticked.";
    return;
  }
  said.textContent = "";
  if (!(await changeOrder("ready_to_order", { ticked }))) return;
  byId("order-changed").textContent = "";
  selectYourOrder();
  said.textContent = "List of " + count(ticked.length, "item", "items") + " saved. Copy the selected text.";
  try {
    await navigator.clipboard.writeText(yourOrderText());
    said.textContent = "List of " + count(ticked.length, "item", "items") + " saved and copied.";
  } catch (error) {
    // The selected lines of "Your order" are what the person copies.
  }
});

byId("order-change").addEventListener("click", () => {
  // The dialog keeps the value of its last close; the Escape key sets none.
  byId("order-warn").returnValue = "";
  byId("order-warn").showModal();
});

byId("order-warn").addEventListener("close", async () => {
  if (byId("order-warn").returnValue !== "ok") return;
  if (await changeOrder("change_what_i_ordered")) {
    byId("order-copied").textContent = "Change the ticks, then press \"I'm ready to order\" again. The earlier list is kept.";
  }
});

byId("order-another").addEventListener("click", async () => {
  if (await changeOrder("start_another_order")) {
    // A new list starts with the ticks of the program, not with the ones of the last list.
    orderTicks.clear();
    loadOrder();
    byId("order-copied").textContent = "A new list. Your earlier list still waits for its receipt.";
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

/** What a kept recipe shows when its meal is open: one question, and each line of its
 *  page in the order of the page, with a tick box where the line names a thing to buy. A
 *  tick adds the thing to the next order at once, and taking the tick off takes the thing
 *  off the order again. A thing that is an essential of the next order says so, and can
 *  be ticked too. Below are the pantry and the two costs. The line of the meal
 *  has the count; it is set here too, so that it follows a tick. */
function renderKept(box, kept) {
  box.replaceChildren();
  // A tick is the addition that this line made: the same words. Another line of the
  // next order that is the thing, an essential or an addition of another day, is said
  // beside the line and is not changed from here.
  const added = (thing) => Boolean(thing.in_next_order) && thing.addition !== null;
  const can = kept.to_buy.filter((thing) => thing.add);
  const missing = can.filter((thing) => !added(thing)).length;
  const meal = box.closest(".meal");
  if (meal) {
    const mark = meal.querySelector(".keptmark");
    mark.textContent = can.length === 0 ? "recipe" : missing ? "recipe, " + missing + " to buy" : "recipe, all in your next order";
    // The search words are for a meal that has no recipe yet.
    meal.querySelector(".search").hidden = true;
  }
  box.append(el("div", "kept", kept.title + (kept.makes ? ", makes " + kept.makes : "") + "."));
  if (can.length > 0) box.append(el("div", "askline", "Add these ingredients to next order?"));

  // Each line of the page, with the thing to buy that is from it. A thing is from one
  // line; a thing whose line the page does not have is listed after the lines.
  const left = kept.to_buy.slice();
  const rows = kept.lines.map((text) => {
    const at = left.findIndex((thing) => thing.line === text);
    return { text: text, thing: at < 0 ? null : left.splice(at, 1)[0] };
  }).concat(left.map((thing) => ({ text: thing.thing, thing: thing })));
  const list = el("div", "buy");
  for (const row of rows) {
    const thing = row.thing;
    const line = el(thing && thing.add ? "label" : "div", "line");
    const words = el("span", "what", row.text);
    if (thing && thing.recipe_says) words.append(el("span", "m", " \u2192 you buy " + thing.thing));
    if (!thing || !thing.add) {
      // No thing to buy is read in the line, or the thing is of the pantry.
      line.append(el("span", ""), words);
      list.append(line);
      continue;
    }
    const tick = el("input");
    tick.type = "checkbox";
    tick.checked = added(thing);
    if (thing.in_next_order && !added(thing)) {
      // An essential is a reminder of what the household buys often; another addition
      // is one that the person made for a reason of their own. The box stays free.
      words.append(el("span", "m", thing.essential
        ? " \u00b7 usually in your order"
        : " \u00b7 in your next order as: " + thing.in_next_order));
      if (thing.essential) line.title = "Usually in your order: " + thing.in_next_order;
    } else {
      line.title = thing.bought
        ? "You bought: " + thing.bought.product + ", " + thing.bought.price + ", last " + thing.bought.last + "."
        : "Not in your orders before.";
    }
    tick.addEventListener("change", async () => {
      clearProblem();
      // One change at a time: each box of the recipe waits for the answer.
      for (const other of list.querySelectorAll("input[type=checkbox]")) other.disabled = true;
      changedSinceLoad = true;
      try {
        if (tick.checked) {
          const order = await ask("add_to_next_order", { item: thing.add, reason: "recipe" });
          // The newest addition with the words of this thing is the one that was made.
          const made = order.additions.filter((addition) => addition.item === thing.add.trim().split(/\s+/).join(" ")).pop();
          if (!made) {
            // The addition is made and its number is not known: the screen is read again.
            wantedMeal = meal ? meal.querySelector("summary .n").firstChild.textContent : null;
            loadRecipes();
            return;
          }
          thing.in_next_order = thing.add;
          thing.addition = made.id;
          thing.essential = false;
        } else {
          await ask("drop_from_next_order", { id: thing.addition });
          // Another line of the order that is the thing is known again when the screen
          // is loaded.
          thing.in_next_order = null;
          thing.addition = null;
          thing.essential = false;
        }
      } catch (error) {
        showProblem(error);
      }
      // The count and the tick follow what the order holds now. When the person read
      // another page in the meantime, its answer stays in the box.
      if (list.isConnected) renderKept(box, kept);
    });
    line.append(tick, words);
    list.append(line);
  }
  box.append(list);

  const more = el("div", "cost");
  if (kept.pantry.length > 0) {
    more.append(el("div", "", "From the pantry, if you have none: " + kept.pantry.join(", ") + "."));
  }
  // A recipe of the pantry alone has nothing to buy and no cost at home; the price of
  // the meal ordered is said for it too.
  if (kept.to_buy.length > 0) {
    more.append(el("div", "", kept.at_home
      ? "At home: " + kept.at_home.sum + " for " + kept.at_home.priced + " of the " + count(kept.at_home.things, "thing", "things")
        + " to buy, each at the price that you last paid for it."
      : "At home: no thing has a price yet."));
  }
  if (kept.ordered) {
    more.append(el("div", "", "Ordered: about " + kept.ordered.price + " for one " + kept.ordered.dish
      + ", on " + count(kept.ordered.orders, "order", "orders") + "."));
  }
  if (more.children.length > 0) box.append(more);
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
      renderKept(box, kept);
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
  // A meal is one line until the person opens it; one meal is open at a time.
  const card = el("details", "meal");
  card.addEventListener("toggle", () => {
    if (!card.open) return;
    for (const other of document.querySelectorAll("#recipes-list details.meal[open]")) {
      if (other !== card) other.open = false;
    }
    // A tick in one meal changes the order for each meal: after one, a meal that is
    // opened is read again, so that two recipes with one thing do not add it two times.
    if (changedSinceLoad) {
      wantedMeal = dish.name;
      loadRecipes();
    }
  });
  const top = el("summary", "top");
  const name = el("div", "n", dish.name);
  name.append(el("span", "keptmark", ""));
  top.append(name, el("div", "num", dish.orders), el("div", "num places", dish.places),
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
  card.append(top, out, search, paste);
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

/** The meal that the person chose on "What we eat out"; the Recipes screen goes to it once. */
let wantedMeal = null;

/** Whether a tick changed the next order since the screen was read. */
let changedSinceLoad = false;

/** The recipes are of FreshDirect: its prices, what was bought there, and a tick adds to
 *  the next order from FreshDirect. So the screen opens the tab of FreshDirect first. */
async function openRecipes() {
  try {
    tabOpenings += 1;
    await ask("show_grocer", { grocer: "freshdirect" });
  } catch (error) {
    showProblem(error);
    return;
  }
  loadRecipes();
}

async function loadRecipes() {
  const wanted = wantedMeal;
  wantedMeal = null;
  changedSinceLoad = false;
  try {
    const same = (dish) => dish.name.toLowerCase() === wanted.toLowerCase();
    let view = await ask("recipes", { top: 25 });
    // A meal further down the list than the screen shows: show the list as far as it.
    if (wanted && !view.dishes.some(same)) view = await ask("recipes", { top: 200 });
    renderRecipes(view);
    if (!wanted) return;
    const input = byId("recipe-address-" + view.dishes.findIndex(same));
    if (input) {
      // The meal is opened: its recipe when one is kept, and the field for an address.
      const meal = input.closest("details.meal");
      meal.open = true;
      meal.scrollIntoView({ block: "center" });
      input.focus();
    }
  } catch (error) {
    showProblem(error);
  }
}

// ---- What we eat at home.

/** The products of the screen, as the program gave them: the field finds among them. */
let homeProducts = [];
/** The reasons that an addition can have, for the question after a tick. */
let homeReasons = [];
/** A reason in the few words of the question; a reason that is not here has its phrase. */
const SHORT_REASONS = {
  "out-of-stock": "out of stock",
  "running-low": "running low",
  "recipe": "for a recipe",
  "new-food": "new to try",
  "repeat-favorite": "favorite",
};

/** One product: its tick, its name, and its numbers. A tick asks why, on a line below the
 *  name; the answer adds the product to the next order at once. A tick that is taken off
 *  takes that addition off the order. */
function homeRow(product) {
  const row = el(product.addable ? "label" : "div", "row");
  const name = el("span", "n", product.name);
  if (product.addition !== null) name.append(el("span", "because", " \u00b7 in your next order, " + product.reason));
  const cells = [name, el("span", "num", product.orders), el("span", "num", product.price), el("span", "num last", product.last)];
  if (!product.addable) {
    row.append(el("span", ""), ...cells);
    return row;
  }
  const tick = el("input");
  tick.type = "checkbox";
  tick.checked = product.addition !== null;
  tick.setAttribute("aria-label", "Add to next order: " + product.name);
  row.append(tick, ...cells);
  // The row is drawn again from what the product is now. When the field drew the list
  // again in the meantime, this row is not on the screen, and the list is drawn again.
  const redraw = () => {
    if (row.isConnected) row.replaceWith(homeRow(product));
    else renderHome();
  };
  tick.addEventListener("change", async () => {
    clearProblem();
    const asked = row.querySelector(".why");
    if (asked) asked.remove();
    if (tick.checked) {
      // The question. Nothing is added until it has its answer.
      const why = el("span", "why");
      // A press beside a reason is no press of the box: the question stays.
      why.addEventListener("click", (event) => {
        if (event.target.tagName !== "BUTTON") event.preventDefault();
      });
      why.append(el("span", "", "Why?"));
      for (const reason of homeReasons) {
        const pick = el("button", "", SHORT_REASONS[reason.value] || reason.phrase);
        pick.type = "button";
        pick.title = reason.phrase;
        pick.addEventListener("click", async (event) => {
          // The button is in the label of the box: its press is no press of the box.
          event.preventDefault();
          clearProblem();
          for (const other of why.querySelectorAll("button")) other.disabled = true;
          tick.disabled = true;
          try {
            const order = await ask("add_to_next_order", { item: product.name, reason: reason.value });
            // The newest addition with the words of the product is the one that was made.
            const words = product.name.trim().split(/\s+/).join(" ");
            const made = order.additions.filter((addition) => addition.item === words).pop();
            if (!made) {
              loadHome();
              return;
            }
            product.addition = made.id;
            product.reason = made.reason;
          } catch (error) {
            showProblem(error);
          }
          redraw();
        });
        why.append(pick);
      }
      row.append(why);
      return;
    }
    if (product.addition === null) return;
    // One change at a time: the box waits for the answer.
    tick.disabled = true;
    try {
      await ask("drop_from_next_order", { id: product.addition });
      product.addition = null;
      product.reason = null;
    } catch (error) {
      // The order is not what the screen knows: the list is read again.
      showProblem(error);
      loadHome();
      return;
    }
    redraw();
  });
  return row;
}

function renderHome() {
  const list = byId("home-list");
  list.replaceChildren();
  // Each word of the field is in the name, in each way of capitals.
  const words = byId("home-find").value.toLowerCase().split(/\s+/).filter(Boolean);
  const found = homeProducts.filter((product) => {
    const name = product.name.toLowerCase();
    return words.every((word) => name.includes(word));
  });
  if (found.length === 0) {
    list.append(el("p", "none", "No product has these words."));
    return;
  }
  const head = el("div", "row head");
  head.append(el("span", ""), el("span", "", "Product"), el("span", "num", "Orders"), el("span", "num", "Price"), el("span", "num last", "Last"));
  list.append(head);
  for (const product of found) list.append(homeRow(product));
}

async function loadHome() {
  try {
    const view = await ask("groceries");
    const sub = byId("home-sub");
    const list = byId("home-list");
    const find = byId("home-find");
    homeProducts = view.products;
    homeReasons = view.reasons;
    renderTabs("home-tabs", view, loadHome);
    find.hidden = view.products.length === 0;
    const askLine = byId("home-ask");
    askLine.hidden = view.products.length === 0;
    askLine.textContent = "Tick a product to add it to your next order from " + view.grocer + ".";
    if (view.products.length === 0) {
      sub.textContent = "No order from " + view.grocer + " yet.";
      list.replaceChildren();
      const none = el("p", "none", "When your receipts are read, each product that you buy is listed here. ");
      const go = el("button", "btn small", "Get your receipts");
      go.type = "button";
      go.addEventListener("click", () => show("import"));
      none.append(go);
      list.append(none);
      return;
    }
    sub.textContent = count(view.products.length, "product", "products") + " in your "
      + count(view.orders, "order", "orders") + " from " + view.grocer + ", the one that you buy most often first.";
    renderHome();
  } catch (error) {
    showProblem(error);
  }
}

byId("home-find").addEventListener("input", renderHome);

// ---- What we eat out.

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
