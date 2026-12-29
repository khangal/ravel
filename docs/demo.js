// Two things: terminals that type themselves, and the thread between them.
// Without this script the page is complete, only still.
"use strict";

const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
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

// With reduced motion, everything is there from the start and Play is a choice.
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

// ---- The thread ----

const NS = "http://www.w3.org/2000/svg";
const COLORS = {
  task: ["#d02540", "#96152b"],
  idea: ["#e09a00", "#a86d00"],
};
const CLOTH = "#d5e1ee";
const DIRECTIONS = { right: [1, 0], left: [-1, 0], up: [0, -1] };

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

function draw(points, [color, shade], cased) {
  const add = (d, stroke, width, dash) => {
    const path = document.createElementNS(NS, "path");
    path.setAttribute("d", d);
    path.setAttribute("fill", "none");
    path.setAttribute("stroke", stroke);
    path.setAttribute("stroke-width", width);
    path.setAttribute("stroke-linejoin", "round");
    path.setAttribute("stroke-linecap", dash ? "butt" : "round");
    if (dash) path.setAttribute("stroke-dasharray", dash);
    svg.append(path);
  };
  const line = (some) => "M" + some.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L");
  // In short pieces, each with a gap around it, so that it crosses itself.
  const step = cased ? 7 : points.length;
  for (let n = 0; n < points.length - 1; n += step) {
    const piece = points.slice(n, n + step + 1);
    if (cased) add(line(piece.slice(1, -1)), CLOTH, 9);
    add(line(piece), color, 4.5);
    add(line(piece), shade, 4.5, "1.2 4.8");
  }
}

function weave() {
  svg.replaceChildren();
  const [width, height] = [document.body.clientWidth, document.body.scrollHeight];
  svg.setAttribute("width", width);
  svg.setAttribute("height", height);
  const narrow = matchMedia("(max-width: 58rem)").matches;
  const box = where(document.querySelector(".tangle"));
  // Not laid out yet. The next change of size comes back here.
  if (!box.w || !box.h) return;

  const strands = [
    { name: "idea", phase: 0.9, turns: 5.4, foot: 0.72 },
    { name: "task", phase: 3.6, turns: -6.6, foot: 0.4 },
  ];
  for (const { name, phase, turns, foot } of strands) {
    const pins = [...document.querySelectorAll(`.pin[data-thread="${name}"]`)]
      .filter((pin) => pin.getClientRects().length)
      .map((pin) => {
        const [dx, dy] = (!narrow && DIRECTIONS[pin.dataset.to]) || [0, 1];
        const { x, y } = where(pin);
        return { x, y, dx, dy, loops: narrow ? 0 : +pin.dataset.loops || 0 };
      });
    const scribble = tangle(box, phase, turns);
    const [[ax, ay], [bx, by]] = scribble.slice(-2);
    const speed = Math.hypot(bx - ax, by - ay);
    const loose = { x: bx, y: by, dx: (bx - ax) / speed, dy: (by - ay) / speed };
    const out = { x: box.x + box.w * foot, y: box.y + box.h, dx: 0, dy: 1 };
    join(loose, out, scribble);
    draw(scribble, COLORS[name], true);

    const points = [[out.x, out.y]];
    let at = out;
    for (const pin of pins) {
      join(at, pin, points);
      at = pin.loops ? coil(pin, pin.loops, points) : pin;
    }
    draw(points, COLORS[name], false);
  }
}

// It is pulled down the page as you scroll.
function pull() {
  if (still) return;
  const end = document.body.scrollHeight;
  const reached = scrollY + innerHeight * 0.85;
  const cut = scrollY + innerHeight > end - 80 ? 0 : Math.max(0, end - reached);
  svg.style.clipPath = `inset(0 0 ${cut}px 0)`;
}

let drawnFor = "";
function redraw() {
  const size = `${document.body.clientWidth} ${document.body.scrollHeight}`;
  if (size !== drawnFor) {
    drawnFor = size;
    weave();
  }
  pull();
}
document.fonts.ready.then(redraw);
new ResizeObserver(redraw).observe(document.body);
addEventListener("scroll", () => requestAnimationFrame(pull), { passive: true });
