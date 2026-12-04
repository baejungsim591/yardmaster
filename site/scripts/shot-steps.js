// Page-side helpers for scripts/shots.mjs, evaluated in the app before each step.
// A step is a short expression over these, e.g. `click("Risks")` or `scrollTo("Agents")`.
// Elements are found by visible text: the deepest element whose text starts with it.
(() => {
  const CLICKABLE =
    "button, a, summary, label, select, [role=tab], [role=button], [role=menuitem], [role=option], [role=row], [role=checkbox], [role=switch], tr, li";
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const text = (el) => (el.innerText ?? el.textContent ?? "").replace(/\s+/g, " ").trim();
  const visible = (el) => {
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  };

  /** The `n`th deepest visible element whose text is `label`, else starts with it. */
  function find(label, n = 0, root = document.body) {
    const hits = [...root.querySelectorAll("*")].filter(
      (el) =>
        visible(el) &&
        text(el).startsWith(label) &&
        ![...el.children].some((c) => visible(c) && text(c).startsWith(label)),
    );
    const exact = hits.filter((el) => text(el) === label);
    const el = (exact.length ? exact : hits)[n];
    if (!el) throw new Error(`nothing reads "${label}" (match ${n})`);
    return el;
  }
  const target = (el) => el.closest(CLICKABLE) ?? el;
  const fire = (el, type, init = {}) =>
    el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, view: window, ...init }));

  /** Clicks the control around the `n`th element reading `label` (inside `within`, a selector). */
  async function click(label, n = 0, within) {
    const root = within ? document.querySelector(within) : document.body;
    if (!root) throw new Error(`no ${within}`);
    const el = target(find(label, n, root));
    el.scrollIntoView({ block: "nearest" });
    for (const t of ["pointerdown", "mousedown", "pointerup", "mouseup"]) fire(el, t);
    el.click();
    await sleep(500);
  }
  /** Clicks the first element matching a CSS selector. */
  async function css(selector, n = 0) {
    const el = document.querySelectorAll(selector)[n];
    if (!el) throw new Error(`no element for ${selector}`);
    el.click();
    await sleep(500);
  }
  /** Opens the context menu on the element reading `label`. */
  async function rightClick(label, n = 0) {
    const el = find(label, n);
    const r = el.getBoundingClientRect();
    fire(el, "contextmenu", { button: 2, clientX: r.left + 20, clientY: r.top + r.height / 2 });
    await sleep(500);
  }
  /** Types into an input or textarea (the first one matching `selector`), as React sees it. */
  async function type(selector, value) {
    const el = document.querySelector(selector);
    if (!el) throw new Error(`no field for ${selector}`);
    el.focus();
    const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, "value").set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    await sleep(900);
  }
  /** Scrolls the element reading `label` to the top of its scroll container. */
  async function scrollTo(label, n = 0, offset = 12) {
    const heading = [...document.querySelectorAll("h1, h2, h3, h4")].find((h) => visible(h) && text(h) === label);
    const el = heading ?? find(label, n);
    // Every scrolling ancestor, innermost first: a list column can scroll inside the page.
    for (let box = el.parentElement; box; box = box.parentElement) {
      if (box.scrollHeight > box.clientHeight + 2 && /(auto|scroll)/.test(getComputedStyle(box).overflowY))
        box.scrollTop += el.getBoundingClientRect().top - box.getBoundingClientRect().top - offset;
    }
    await sleep(400);
  }
  /** Scrolls the page's main scroll area (or the `n`th scroll area) by `px`. */
  async function scrollBy(px, n = 0) {
    const boxes = [...document.querySelectorAll("*")].filter(
      (b) => b.scrollHeight > b.clientHeight + 2 && /(auto|scroll)/.test(getComputedStyle(b).overflowY),
    );
    if (!boxes[n]) throw new Error(`no scroll area ${n}`);
    boxes[n].scrollTop += px;
    await sleep(400);
  }
  /** Blurs the focused element so no focus ring shows in the capture. */
  const blur = () => document.activeElement?.blur?.();

  window.__shot = { find, click, css, rightClick, type, scrollTo, scrollBy, blur, sleep };
})();
