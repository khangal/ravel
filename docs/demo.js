// Terminals that type themselves, and two threads that follow you down the page.
// Without this script the page is complete, only still.
"use strict";

// Animations are on for everyone. Someone who asked their computer for less
// motion gets a link to a still page.
const still = new URLSearchParams(location.search).get("motion") === "off";
document.documentElement.classList.toggle("still", still);
if (still || matchMedia("(prefers-reduced-motion: reduce)").matches) {
  const link = document.querySelector(".motion");
  link.hidden = false;
  link.href = still ? location.pathname : "?motion=off";
  link.textContent = still ? "Turn animations on" : "Turn animations off";
}
const wait = (ms) => new Promise((done) => setTimeout(done, ms));

// ---- Terminals ----

class Scene {
  constructor(root) {
    this.root = root;
    this.lines = [...root.querySelectorAll(".screen > p")];
    this.run = 0;
    this.button = document.createElement("button");
    this.button.type = "button";
    this.button.className = "replay";
    this.button.addEventListener("click", () => (this.playing ? this.finish() : this.play()));
    const terms = root.querySelectorAll(".term");
    terms[terms.length - 1].append(this.button);
    this.typed = new Map();
    for (const line of this.lines) {
      const text = line.querySelector(".type");
      if (text) this.typed.set(line, { text, full: text.textContent });
    }
    this.finish();
  }

  label(playing) {
    this.playing = playing;
    this.button.textContent = playing ? "Skip to the end" : this.played ? "Replay" : "Play";
    this.played ||= playing;
  }

  finish() {
    this.run += 1;
    for (const line of this.lines) line.classList.remove("off");
    for (const { text, full } of this.typed.values()) text.textContent = full;
    this.label(false);
  }

  clear() {
    this.run += 1;
    for (const { text, full } of this.typed.values()) text.textContent = full;
    for (const line of this.lines) line.classList.add("off");
  }

  async play() {
    this.clear();
    this.label(true);
    const run = this.run;
    await wait(350);
    for (const line of this.lines) {
      if (run !== this.run) return;
      line.classList.remove("off");
      const typed = this.typed.get(line);
      if (!typed) {
        await wait(line.classList.contains("say") ? 380 : 70);
        continue;
      }
      // The rest of the text keeps its place, so nothing on the page moves.
      const shown = Object.assign(document.createElement("span"), { className: "shown" });
      const rest = Object.assign(document.createElement("span"), { className: "rest" });
      rest.textContent = typed.full;
      typed.text.replaceChildren(shown, rest);
      await wait(450);
      for (let n = 1; n <= typed.full.length; n++) {
        if (run !== this.run) return;
        shown.textContent = typed.full.slice(0, n);
        rest.textContent = typed.full.slice(n);
        await wait(typed.full[n - 1] === " " ? 55 : 32);
      }
      await wait(420);
      if (run !== this.run) return;
      typed.text.textContent = typed.full;
      await wait(180);
    }
    if (run === this.run) this.label(false);
  }
}

const scenes = [...document.querySelectorAll(".scene")].map((root) => new Scene(root));

// On the still page, everything is there from the start and Play is a choice.
if (!still) {
  const seen = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        seen.unobserve(entry.target);
        scenes.find((scene) => scene.root.contains(entry.target)).play();
      }
    },
    { rootMargin: "0px 0px -35% 0px" },
  );
  for (const scene of scenes) {
    const term = scene.root.querySelector(".term");
    // Whoever arrives further down does not get the scenes above played.
    if (term.getBoundingClientRect().bottom < 0) continue;
    scene.clear();
    seen.observe(term);
  }
}

// ---- Copy buttons ----

for (const block of document.querySelectorAll("pre")) {
  const text = block.textContent;
  const button = Object.assign(document.createElement("button"), {
    type: "button",
    className: "copy",
    textContent: "Copy",
  });
  button.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(text);
      button.textContent = "Copied";
    } catch {
      getSelection().selectAllChildren(block.querySelector("code"));
      button.textContent = "Press ⌘C";
    }
    setTimeout(() => (button.textContent = "Copy"), 2000);
  });
  block.append(button);
}

// ---- The threads ----

const NS = "http://www.w3.org/2000/svg";
const COLORS = {
  task: ["#d02540", "#96152b"],
  idea: ["#e09a00", "#a86d00"],
};
const CLOTH = "#d5e1ee";
const DIRECTIONS = { right: [1, 0], left: [-1, 0], up: [0, -1] };
// Points in one piece of the ball. Each has a gap around it, so it crosses itself.
const PIECE = 7;

const $ = (selector, root = document) => root.querySelector(selector);
const clamp = (n) => Math.min(1, Math.max(0, n));

const svg = document.createElementNS(NS, "svg");
svg.id = "threads";
svg.setAttribute("aria-hidden", "true");
document.body.prepend(svg);

const where = (el) => {
  const box = el.getBoundingClientRect();
  return { x: box.left + scrollX, y: box.top + scrollY, w: box.width, h: box.height };
};

/** Points of a loosely wound ball: ovals that turn and change their width. */
function tangle(box, phase, turns) {
  const points = [];
  const size = Math.min(box.w * 0.5, box.h * 0.4);
  const [cx, cy] = [box.x + box.w * 0.52, box.y + box.h * 0.42];
  for (let n = 0; n <= 480; n++) {
    const t = (n / 480) * Math.PI * 2;
    const tilt = t * 0.9 * Math.sign(turns) + phase + 0.5 * Math.sin(t * 2.3 + phase);
    const long = size * (0.88 + 0.14 * Math.sin(t * 3.1 + phase));
    const short = size * (0.55 + 0.33 * Math.sin(t * 1.7 + phase * 2));
    const [u, v] = [long * Math.cos(t * turns), short * Math.sin(t * turns)];
    points.push([
      cx + size * 0.12 * Math.sin(t * 2 + phase) + u * Math.cos(tilt) - v * Math.sin(tilt),
      cy + size * 0.12 * Math.cos(t * 3) + u * Math.sin(tilt) + v * Math.cos(tilt),
    ]);
  }
  return points;
}

/** A curve between two pins that leaves and arrives in their directions. */
function join(from, to, points) {
  const reach = Math.max(Math.hypot(to.x - from.x, to.y - from.y) * 0.45, 20);
  const a = [from.x + from.dx * reach, from.y + from.dy * reach];
  const b = [to.x - to.dx * reach, to.y - to.dy * reach];
  for (let n = 1; n <= 40; n++) {
    const t = n / 40;
    const s = 1 - t;
    const mix = (p, q, r, e) => s * s * s * p + 3 * s * s * t * q + 3 * s * t * t * r + t * t * t * e;
    points.push([mix(from.x, a[0], b[0], to.x), mix(from.y, a[1], b[1], to.y)]);
  }
}

/** Loops in a row, as in handwriting. Returns the point where the thread goes on. */
function coil(at, loops, points) {
  let last = at;
  for (let n = 1; n <= loops * 40; n++) {
    const t = (n / 40) * Math.PI * 2;
    const radius = 27 + 6 * Math.sin(t * 0.4 + 2);
    last = {
      ...at,
      x: at.x + at.dx * (9 * t + radius * Math.sin(t)),
      y: at.y + radius * (1 - Math.cos(t)),
    };
    points.push([last.x, last.y]);
  }
  return last;
}

const line = (points) => (points.length > 1 ? "M" + points.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L") : "");

function stroke(color, width, dash) {
  const path = document.createElementNS(NS, "path");
  path.setAttribute("fill", "none");
  path.setAttribute("stroke", color);
  path.setAttribute("stroke-width", width);
  path.setAttribute("stroke-linejoin", "round");
  path.setAttribute("stroke-linecap", dash ? "butt" : "round");
  if (dash) path.setAttribute("stroke-dasharray", dash);
  svg.append(path);
  return path;
}

/** One thread: its half of the ball, and its way down the page. */
class Thread {
  constructor(name, ball, box, narrow) {
    Object.assign(this, { name, ball, box });
    const [color, shade] = COLORS[name];
    this.out = { x: box.x + box.w * ball.foot, y: box.y + box.h, dx: 0, dy: 1 };
    this.pieces = Array.from({ length: Math.ceil(520 / PIECE) }, () => [
      stroke(CLOTH, 9),
      stroke(color, 4.5),
      stroke(shade, 4.5, "1.2 4.8"),
    ]);
    this.wind(0);

    this.points = [[this.out.x, this.out.y]];
    this.files = [];
    let at = this.out;
    for (const pin of document.querySelectorAll(`.pin[data-thread="${name}"]`)) {
      if (!pin.getClientRects().length) continue;
      const [dx, dy] = (!narrow && DIRECTIONS[pin.dataset.to]) || [0, 1];
      const to = { ...where(pin), dx, dy };
      join(at, to, this.points);
      if ("files" in pin.dataset) this.files.push(this.points.length - 1);
      const loops = narrow ? 0 : +pin.dataset.loops || 0;
      at = loops ? coil(to, loops, this.points) : to;
    }
    // How far down you must be for the thread to reach each point. Going
    // sideways or up takes some scrolling too, so that it never jumps.
    this.gate = [this.out.y];
    for (let n = 1; n < this.points.length; n++) {
      const [[ax, ay], [bx, by]] = [this.points[n - 1], this.points[n]];
      this.gate.push(Math.max(this.gate[n - 1] + Math.hypot(bx - ax, by - ay) * 0.22, by));
    }
    this.runs = [];
    for (let from = 0; from < this.points.length - 1; from += 40) {
      this.runs.push({ from, to: Math.min(from + 40, this.points.length - 1), paths: [stroke(color, 4.5), stroke(shade, 4.5, "1.2 4.8")] });
    }
  }

  /** The ball turns over and gets smaller while the thread is pulled from it. */
  wind(pulled) {
    if (this.pulled === pulled) return;
    this.pulled = pulled;
    const points = tangle(this.box, this.ball.phase + pulled * 1.9, this.ball.turns);
    const [[ax, ay], [bx, by]] = points.slice(-2);
    const speed = Math.hypot(bx - ax, by - ay);
    join({ x: bx, y: by, dx: (bx - ax) / speed, dy: (by - ay) / speed }, this.out, points);
    const gone = pulled * 330;
    this.pieces.forEach((paths, n) => {
      const from = n * PIECE;
      const piece = from < gone ? [] : points.slice(from, from + PIECE + 1);
      paths[0].setAttribute("d", line(piece.slice(1, -1)));
      paths[1].setAttribute("d", line(piece));
      paths[2].setAttribute("d", line(piece));
    });
  }

  /** The place at a point of the thread, given as a number with a fraction. */
  at(n) {
    const from = Math.min(Math.max(0, Math.floor(n)), this.points.length - 2);
    const part = clamp(n - from);
    const [[ax, ay], [bx, by]] = [this.points[from], this.points[from + 1]];
    return [ax + (bx - ax) * part, ay + (by - ay) * part];
  }

  /** Draw the thread as far as it gets when you are this far down. */
  reach(down) {
    const last = this.points.length - 1;
    let [low, high] = [0, last];
    while (low < high) {
      const middle = Math.ceil((low + high) / 2);
      if (this.gate[middle] <= down) low = middle;
      else high = middle - 1;
    }
    this.tip = low === last ? last : low + clamp((down - this.gate[low]) / (this.gate[low + 1] - this.gate[low]));
    const end = this.at(this.tip);
    for (const run of this.runs) {
      const state = this.tip >= run.to ? "all" : this.tip <= run.from ? "none" : this.tip;
      if (run.state === state) continue;
      run.state = state;
      const some = state === "all" ? this.points.slice(run.from, run.to + 1) : state === "none" ? [] : [...this.points.slice(run.from, Math.floor(this.tip) + 1), end];
      for (const path of run.paths) path.setAttribute("d", line(some));
    }
    const [bx, by] = this.at(this.tip - 1.2);
    const [cx, cy] = this.at(this.tip + 1.2);
    this.end = { x: end[0], y: end[1], angle: (Math.atan2(cy - by, cx - bx) * 180) / Math.PI };
  }
}

// ---- What the threads carry, and what they pass ----

const take = (id) => $(`#${id}`).cloneNode(true);
const place = (el, { x, y, angle = 0 }, size = 1) => el.setAttribute("transform", `translate(${x.toFixed(1)} ${y.toFixed(1)}) rotate(${angle.toFixed(1)}) scale(${size})`);

const [needle, moth] = [take("needle"), take("moth")];
// The five items that the page copies to Dropbox: one of them is still an idea.
const files = ["task", "task", "task", "idea", "task"].map((kind) => {
  const file = take("file");
  $(".title", file).setAttribute("stroke", COLORS[kind][0]);
  return file;
});
const cat = $(".cat");
const leaves = [...document.querySelectorAll(".leaf")].reverse();
const windings = [...document.querySelectorAll(".wound path")];
let threads = [];
let spots = {};

function weave() {
  svg.replaceChildren();
  svg.setAttribute("width", document.body.clientWidth);
  svg.setAttribute("height", document.body.scrollHeight);
  const narrow = matchMedia("(max-width: 58rem)").matches;
  const box = where($(".tangle"));
  threads = [];
  // Not laid out yet. The next change of size comes back here.
  if (!box.w || !box.h) return;
  threads = [
    new Thread("idea", { phase: 0.9, turns: 5.4, foot: 0.72 }, box, narrow),
    new Thread("task", { phase: 3.6, turns: -6.6, foot: 0.4 }, box, narrow),
  ];
  svg.append(...files, moth, needle);
  const monday = where($(".monday"));
  const calendar = $(".calendar");
  spots = {
    small: narrow ? 0.62 : 1,
    out: box.y + box.h,
    cat: where(cat),
    // It may be stuck to the window now, so count from its text column.
    calendar: monday.y + where(calendar).y - where(calendar.parentElement).y + (narrow ? 0 : 80),
    spool: where($(".spool")).y,
  };
}

function pose(y) {
  if (!threads.length) return;
  const [idea, task] = threads;
  const high = innerHeight;
  const atEnd = still || y >= document.body.scrollHeight - high - 2;
  // The threads end at about two thirds of the window, and at the ball at first.
  const early = Math.max(0, high * 0.68 - spots.out) * Math.max(0, 1 - y / 500);
  const down = atEnd ? Infinity : y + high * 0.68 - early;
  for (const thread of threads) {
    if (y < spots.out + 100 || !thread.pulled) thread.wind(still ? 0 : clamp(y / spots.out));
    thread.reach(down);
  }

  place(needle, task.end, spots.small);
  // The wings beat with the way it has come, so it rests when you do.
  const landed = idea.tip >= idea.points.length - 1;
  place(moth, landed ? { ...idea.end, angle: -90 } : idea.end, spots.small);
  $(".wings", moth).setAttribute("transform", `scale(1 ${landed ? 1 : (0.68 + 0.32 * Math.cos(idea.tip * 0.9)).toFixed(2)})`);

  // Item files follow the needle from one computer through the folder to the other.
  const [first, last] = [task.files[0], task.files.at(-1)];
  files.forEach((file, n) => {
    const spot = task.tip - 9 - n * 7;
    file.style.display = spot > first && spot < last ? "" : "none";
    if (file.style.display) return;
    const [x, top] = task.at(spot);
    place(file, { x, y: top, angle: 8 * Math.sin(spot * 0.5) }, spots.small);
  });

  // The cat watches the needle and reaches for it.
  const head = { x: spots.cat.x + spots.cat.w * 0.48, y: spots.cat.y + spots.cat.h * 0.3 };
  const [far, tall] = [task.end.x - head.x, task.end.y - head.y];
  const away = Math.hypot(far, tall) || 1;
  $(".pupils", cat).setAttribute("transform", `translate(${((far / away) * 3.4).toFixed(1)} ${((tall / away) * 2.4).toFixed(1)})`);
  const lift = still ? 0 : clamp(1.7 - away / 130);
  const swat = lift * (1 + 0.16 * Math.sin(y / 13));
  $(".paw", cat).setAttribute("d", `M84 96Q${94 + 10 * swat} ${104 - 12 * swat} ${92 + 22 * swat} ${122 - 46 * swat}`);
  const sway = still ? 0 : 9 * Math.sin(y / 60);
  $(".tail", cat).setAttribute("d", `M34 122C2 124 ${-2 - sway} 96 ${14 + sway} ${82 + Math.abs(sway) / 3}`);

  // From Wednesday to Monday, a leaf at a time.
  const days = still ? 5 : clamp((y + high * 0.92 - spots.calendar) / (high * 0.5)) * 5.6;
  leaves.forEach((leaf, n) => {
    const torn = n === leaves.length - 1 ? 0 : clamp(days - n);
    leaf.setAttribute("opacity", torn < 1 ? (1 - torn ** 3).toFixed(2) : 0);
    leaf.setAttribute("transform", `translate(${(n % 2 ? -1 : 1) * 46 * torn ** 2} ${120 * torn ** 2}) rotate(${(n % 2 ? 1 : -1) * 34 * torn} 75 26)`);
  });
  $(".ring").setAttribute("stroke-dashoffset", still ? 0 : 100 - 100 * clamp((days - 5) / 0.6));

  // At the end, what was a tangle is on a spool.
  const wound = atEnd ? 1 : clamp((down - spots.spool + 40) / 170);
  windings.forEach((path, n) => (path.style.opacity = wound * windings.length > n ? 1 : 0));
}

// Everything trails the scrolling a little, and stops when it has caught up.
let shown = null;
let before = 0;
let moving = false;
function follow(now) {
  const step = Math.min(now - before, 50);
  before = now;
  shown += (scrollY - shown) * (1 - Math.exp(-step / 110));
  moving = Math.abs(scrollY - shown) > 0.4;
  if (!moving) shown = scrollY;
  pose(shown);
  if (moving) requestAnimationFrame(follow);
}
function scrolled() {
  if (still || moving) return;
  moving = true;
  before = performance.now();
  requestAnimationFrame(follow);
}

let drawnFor = "";
function redraw() {
  const size = `${document.body.clientWidth} ${document.body.scrollHeight} ${innerHeight}`;
  if (size === drawnFor) return;
  drawnFor = size;
  shown ??= scrollY;
  weave();
  pose(shown);
}
document.fonts.ready.then(redraw);
new ResizeObserver(redraw).observe(document.body);
addEventListener("resize", redraw);
addEventListener("scroll", scrolled, { passive: true });
