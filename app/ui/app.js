// The screens of the window. Each text that comes from the program is put into the page as
// text, never as HTML: a name of a dish is a text of a receipt, which a restaurant wrote.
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

function showProblem(error) {
  const box = document.getElementById("problem");
  box.textContent = "Something went wrong: " + String(error);
  box.hidden = false;
}

function clearProblem() {
  const box = document.getElementById("problem");
  box.hidden = true;
  box.textContent = "";
}

function optionsText(dish) {
  const parts = [];
  if (dish.usually.length) parts.push("usually " + dish.usually.join(", "));
  if (dish.sometimes.length) parts.push("sometimes " + dish.sometimes.join(", "));
  return parts.join("; ");
}

function renderEaten(view) {
  const sub = document.getElementById("eaten-sub");
  const list = document.getElementById("eaten-list");
  list.replaceChildren();
  if (view.all_dishes === 0) {
    sub.textContent = "No restaurant order yet.";
    list.append(el("p", "none", "When your receipts are read, the dishes that you order most are listed here."));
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
  clearProblem();
  try {
    const drinks = document.getElementById("eaten-drinks").checked;
    renderEaten(await ask("eaten", { top: 200, drinks: drinks }));
  } catch (error) {
    showProblem(error);
  }
}

document.getElementById("eaten-drinks").addEventListener("change", loadEaten);
loadEaten();
