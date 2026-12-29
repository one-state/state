// The dashboard's script without a browser: a page that is only strings. Used by tests/dashboard.rs:
// `node tests/dashboard.js SCENE [daemon] [key]` prints one JSON line.
const fs = require("fs"), path = require("path"), vm = require("vm");

function open(fetch, {hash = "", store = {}} = {}) {
  const html = fs.readFileSync(path.join(__dirname, "../web/index.html"), "utf8");
  const els = {}, sources = [], noop = () => {};
  const el = id => els[id] = els[id] || {id, innerHTML: "", textContent: "", value: "", dataset: {}, style: {}, classList: {add: noop, remove: noop, toggle: noop, contains: () => false}, querySelectorAll: () => [], querySelector: () => null, addEventListener: noop, focus: noop, remove: noop};
  class EventSource { constructor(url) { this.url = url; this.readyState = 1; sources.push(this); } close() { this.readyState = 2; } }
  const page = {
    console, setTimeout, clearTimeout, clearInterval, URLSearchParams, EventSource, fetch, scrollTo: noop, addEventListener: noop, setInterval: () => 0,
    location: {pathname: "/", hash, reload: noop}, history: {replaceState: noop, back: noop}, navigator: {}, getSelection: () => "", prompt: (_, given) => given, confirm: () => true,
    localStorage: {getItem: k => k in store ? store[k] : null, setItem: (k, v) => store[k] = v},
    document: {title: "", hidden: false, activeElement: {tagName: "BODY"}, body: el("body"), getElementById: el, addEventListener: noop, querySelectorAll: () => [], querySelector: () => null},
  };
  page.window = page;
  vm.createContext(page);
  vm.runInContext(html.slice(html.lastIndexOf("<script>") + 8, html.lastIndexOf("</script>")), page);
  return {el, sources, run: code => vm.runInContext(code, page)};
}

const sleep = ms => new Promise(r => setTimeout(r, ms));
const daemon = (url, key) => (at, o = {}) => fetch(url + at, {...o, headers: {...o.headers, "x-state-operator": key}});
const text = html => html.replace(/<[^>]*>/g, " ").replace(/\s+/g, " ").trim();
const call = (get, method, params) => get("/v1/rpc", {method: "POST", headers: {"content-type": "application/json", "x-state": "1"}, body: JSON.stringify({method, params})}).then(r => r.json()).then(r => r.result);
async function until(ok) { for (let i = 0; i < 200 && !ok(); i++) await sleep(50); }

const SCENES = {
  // the human looks at one project and freezes a file of it (the palette's "Freeze")
  async freeze(get) {
    const d = open(get); await until(() => d.run("S"));
    d.run(`PROJ = projects().find(p => p.startsWith("blog"))`);
    d.run(`freeze("server/post.ts")`); await until(() => d.el("toast").textContent);
    return {toast: d.el("toast").textContent};
  },
  // the same with all projects on the page: what the palette offers, and the choice of one
  async freeze_of_all(get) {
    const d = open(get); await until(() => d.run("S"));
    const offers = d.run(`PROJ = ""; paletteItems("freeze server/post.ts").map(x => x.label)`);
    d.run(`paletteItems("freeze server/post.ts").find(x => x.label.includes("blog")).run()`); await until(() => d.el("toast").textContent);
    return {offers, toast: d.el("toast").textContent};
  },
  // the daemon restarts (or the network is away) while something happens, and comes back
  async reconnect(get) {
    const d = open(get); await until(() => d.sources.length);
    const es = d.sources[0]; es.onopen();
    es.readyState = 0; es.onerror();
    await call(get, "task.create", {agent: "human", title: "While you were away"});
    es.readyState = 1; es.onopen(); await until(() => d.run("S.tasks.length"));
    return {live: d.run("live"), tasks: d.run("S.tasks.map(t => t.title)")};
  },
  // a proxy answered 502 while the server restarted: the browser gives this stream up for good
  async closed(get) {
    const d = open(get); await until(() => d.sources.length);
    d.sources[0].onopen(); d.sources[0].readyState = 2; d.sources[0].onerror(); await until(() => d.sources.length > 1);
    return {streams: d.sources.length};
  },
  // 30 decisions since the human last looked, then a lot of other news
  async since(get) {
    const v = (await call(get, "state.snapshot", {})).version;
    for (let i = 0; i < 30; i++) await call(get, "decision.record", {agent: "human", title: `Rule ${i}`});
    for (let i = 0; i < 320; i++) await call(get, "task.create", {agent: "human", title: `Step ${i}`});
    const d = open(get, {store: {"state:seen": JSON.stringify({v, t: Date.now() - 3600e3})}}); const banner = () => { const t = text(d.run("S ? sinceLine() : ''")); return t.includes("Since then") ? t : ""; };
    await until(banner); const at = banner();
    // one more, and it is one more
    await call(get, "decision.record", {agent: "human", title: "Another"}); d.sources[0].onmessage(); await until(() => banner() !== at);
    const then = banner();
    // the server was set up again: what the browser remembers is of another log
    const e = open(get, {store: {"state:seen": JSON.stringify({v: v + 340, t: Date.now() - 3600e3})}}), anew = () => { const t = text(e.run("S ? sinceLine() : ''")); return t.includes("Since then") ? t : ""; };
    await until(anew);
    return {banner: at, then, anew: anew()};
  },
  // an agent asked something and ended: the human wakes it with the answer, from the item
  async answer(get) {
    const d = open(get); await until(() => d.run("S"));
    const item = () => d.run(`(S.attention.find(a => a.kind === "Message to you") || {}).id`), before = item();
    d.run(`wakeAsk(${JSON.stringify(before)}, S.attention.find(a => a.id === ${JSON.stringify(before)}).agents[0], "In cents")`);
    await d.run(`openInput.run("In cents")`); await d.run("load()");
    return {before, after: item() || null, toast: d.el("toast").textContent};
  },
  // the human chooses their agent with the first question; the next one takes one click
  async hand(get) {
    const d = open(get); await until(() => d.run("S") && d.run("ME && ME.local"));
    const items = () => d.run(`S.attention.filter(a => a.kind === "Message to you")`), page = () => text(d.run("home()"));
    const [first, second] = items(), offers = d.run(`helpers(S.attention.find(a => a.id === ${JSON.stringify(first.id)})).map(a => a.id)`);
    d.run(`handTo = ${JSON.stringify(first.id)}`); const at = page();
    await d.run(`choose(${JSON.stringify(offers[0])}, ${JSON.stringify(first.id)})`); await d.run("load()");
    const after = page(), then = d.run(`decides(S.attention.find(a => a.id === ${JSON.stringify(second.id)})).id`);
    // a page opened later knows it too
    const e = open(get); await until(() => e.run("S") && e.run("ME && ME.local"));
    return {offers, at, after, then, handed: items().find(i => i.id === first.id).handed.to, later: e.run("myAgent().id")};
  },
  // an agent's own steps on the page of its work; by agent, the ones of the project shown
  async steps(get) {
    const d = open(get); await until(() => d.run("S"));
    const id = d.run(`S.agents.find(a => a.kind === "claude").id`), of = p => text(d.run(`PROJ = projects().find(p => p.startsWith("${p}")); workView = "agents"; home()`));
    const e = open(get, {hash: "#agent/" + id}); await until(() => e.run("ONE && ONE.v"));
    return {page: text(e.run("session()")), blog: of("blog"), shop: of("shop")};
  },
  // who paused it, and commits on main that nobody pushed
  async words(get) {
    const d = open(get); await until(() => d.run("S"));
    return {card: text(d.run(`workRow(pieces().working.find(p => p.a.paused), "working")`)), people: d.run(`[{local: true, machine: null}, {name: "ada"}].map(me => { ME = me; return ["human", "human via claude · shop", "human via ada", "human via bo"].map(who); })`), base: text(d.run(`landing(null, {origin: "github.com/acme/shop", branch: "main", base: "origin/main", upstream: "origin/main", unpushed: 3, unpulled: 0, dirty: [], ahead: 3})`))};
  },
  // every page, by its address and by the ones that were
  async pages(get) {
    const at = async hash => { const d = open(get, {hash}), shown = () => text(d.el("page").innerHTML); await until(() => shown() && !shown().includes("Loading…")); return {page: d.run("route.page"), arg: d.run("route.arg"), view: d.run("workView"), text: text(d.el("page").innerHTML)}; };
    const d = open(get); let now = 0;
    // (git is read after the step)
    const seen = () => d.run(`S && S.worktrees.some(w => w.branch === "feed" && w.ahead && w.dirty.length)`);
    for (; now < 100 && !seen(); now++) { await sleep(100); await d.run("load()").catch(() => {}); }
    const tree = d.run(`S.worktrees.find(w => w.branch === "feed").path`), out = {tree};
    for (const h of ["home", "activity", "files", "knowledge", "system", "agents", "branches", "work", "affects"]) out[h] = await at("#" + h);
    for (const h of ["branch", "diff"]) out[h] = await at(`#${h}/${encodeURIComponent(tree)}`);
    out.locked = await at("#files?show=locked");
    const c = open(get, {hash: `#branch/${encodeURIComponent(tree)}?tab=changes`}); await until(() => c.run("ONE && ONE.diff"));
    c.run(`oneFiles.add("server/feed.ts"); render()`);
    return {...out, open: text(c.el("page").innerHTML)};
  },
  // ⌘K: commands before anything is typed; what is typed finds a thing and opens that thing
  async palette(get) {
    const d = open(get); await until(() => d.run("S"));
    const kinds = q => d.run(`paletteItems(${JSON.stringify(q)}).map(x => x.k + ": " + x.label)`);
    const empty = kinds(""), found = kinds("cents");
    d.run(`paletteItems("cents").find(x => x.k === "Decisions").run()`); await sleep(150);
    return {empty, found, open: d.run("[...knowOpen]"), id: d.run("S.decisions[0].id"), tasks: kinds("write the")};
  },
};
const [scene, url, key] = process.argv.slice(2);
SCENES[scene](daemon(url, key)).then(r => { console.log(JSON.stringify(r)); process.exit(0); }, e => { console.error(e); process.exit(1); });
