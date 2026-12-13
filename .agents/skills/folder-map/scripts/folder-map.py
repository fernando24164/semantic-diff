#!/usr/bin/env python3
"""Render `semd --json` output as a self-contained interactive HTML folder map."""

import argparse
import json
import sys
from pathlib import Path

PAGE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>semd folder map</title>
<style>
  :root {
    --bg:#0d1117; --panel:#161b22; --panel2:#1c2129; --line:#30363d;
    --fg:#e6edf3; --dim:#8b949e; --add:#3fb950; --del:#f85149;
    --mod:#d29922; --ren:#58a6ff; --mov:#bc8cff; --shadow:0 8px 24px rgba(0,0,0,.35);
    --syn-kw:#ff7b72; --syn-str:#a5d6ff; --syn-num:#79c0ff; --syn-com:#8b949e; --syn-typ:#d2a8ff;
  }
  @media (prefers-color-scheme: light) {
    :root {
      --bg:#f6f8fa; --panel:#fff; --panel2:#f0f3f6; --line:#d0d7de;
      --fg:#1f2328; --dim:#656d76; --add:#1a7f37; --del:#cf222e;
      --mod:#9a6700; --ren:#0969da; --mov:#8250df; --shadow:0 8px 24px rgba(31,35,40,.12);
      --syn-kw:#cf222e; --syn-str:#0550ae; --syn-num:#953800; --syn-com:#6e7781; --syn-typ:#8250df;
    }
  }
  * { box-sizing:border-box; }
  body { margin:0; background:var(--bg); color:var(--fg);
    font:14px/1.5 ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif; }
  code, .mono { font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; font-size:12.5px; }
  .dim { color:var(--dim); }
  .add { color:var(--add); }
  .del { color:var(--del); }
  header { padding:20px 24px 12px; display:flex; flex-wrap:wrap; gap:16px;
    align-items:flex-end; justify-content:space-between; border-bottom:1px solid var(--line); }
  h1 { margin:0; font-size:20px; letter-spacing:-.01em; }
  #subtitle { margin:2px 0 0; }
  .summary { display:flex; flex-wrap:wrap; gap:8px; }
  .stat { background:var(--panel); border:1px solid var(--line); border-radius:8px;
    padding:6px 10px; font-size:12.5px; }
  .stat b { font-size:15px; }
  .toolbar { position:sticky; top:0; z-index:5; display:flex; flex-wrap:wrap; gap:10px;
    align-items:center; padding:10px 24px; background:color-mix(in srgb, var(--bg) 92%, transparent);
    backdrop-filter:blur(8px); border-bottom:1px solid var(--line); }
  .toolbar input[type=search], .toolbar select { background:var(--panel); color:var(--fg);
    border:1px solid var(--line); border-radius:7px; padding:6px 10px; font:inherit; }
  .toolbar input[type=search] { min-width:240px; flex:1 1 260px; }
  .toolbar button { background:var(--panel); color:var(--fg); border:1px solid var(--line);
    border-radius:7px; padding:6px 10px; font:inherit; cursor:pointer; }
  .toolbar button:hover { background:var(--panel2); }
  .toolbar label { display:flex; gap:6px; align-items:center; cursor:pointer; }
  .legend { display:flex; gap:10px; flex-wrap:wrap; font-size:12px; }
  .legend span::before { content:""; display:inline-block; width:8px; height:8px;
    border-radius:50%; margin-right:5px; background:currentColor; }
  main { padding:20px 24px 48px; display:grid; gap:16px;
    grid-template-columns:repeat(auto-fill,minmax(400px,1fr)); align-items:start; }
  .folder { background:var(--panel); border:1px solid var(--line); border-radius:10px;
    overflow:hidden; box-shadow:var(--shadow); }
  .folder .folder { box-shadow:none; margin:8px 8px 0; border-radius:8px; }
  .folder-head { width:100%; display:flex; gap:10px; align-items:baseline;
    background:none; border:0; color:var(--fg); font:inherit; text-align:left;
    padding:10px 12px; cursor:pointer; }
  .folder-head:hover { background:var(--panel2); }
  .folder-head::before { content:"▾"; color:var(--dim); font-size:11px; }
  .folder.collapsed > .folder-head::before { content:"▸"; }
  .folder.collapsed > .folder-body { display:none; }
  .folder-name { font-weight:600; }
  .folder-stats { margin-left:auto; color:var(--dim); font-size:12px; white-space:nowrap; }
  .folder-body { padding:0 8px 8px; }
  .files { list-style:none; margin:0; padding:0; }
  .file { border-top:1px solid var(--line); }
  .file.hidden { display:none; }
  .file-row { display:flex; align-items:stretch; }
  .file-toggle { flex:1; min-width:0; display:flex; gap:10px; align-items:flex-start;
    background:none; border:0; color:var(--fg); font:inherit; text-align:left;
    padding:8px 10px; cursor:pointer; }
  .file-toggle:hover { background:var(--panel2); }
  .file-toggle[aria-expanded=true] { background:var(--panel2); }
  .cinema-btn { flex:none; background:none; border:0; color:var(--dim); padding:0 10px;
    cursor:pointer; font-size:15px; }
  .cinema-btn:hover { color:var(--fg); background:var(--panel2); }
  .chip { flex:none; margin-top:1px; font-size:11px; text-transform:uppercase;
    letter-spacing:.04em; border:1px solid currentColor; border-radius:999px;
    padding:1px 8px; color:var(--mod); }
  .file[data-status=added] .chip { color:var(--add); }
  .file[data-status=deleted] .chip { color:var(--del); }
  .file[data-status=renamed] .chip,
  .file[data-status=renamed_and_moved] .chip { color:var(--ren); }
  .file[data-status=moved] .chip { color:var(--mov); }
  .path { display:block; min-width:0; word-break:normal; overflow-wrap:break-word;
    font-family:ui-monospace,Menlo,monospace; font-size:12.5px; }
  .file-main { display:flex; flex-direction:column; gap:2px; min-width:0; flex:1; }
  .old-path { color:var(--dim); font-family:inherit; font-size:12px; }
  .meta { display:flex; flex-wrap:wrap; gap:4px 10px; align-items:center;
    color:var(--dim); font-size:11.5px; }
  .skipped { color:var(--mod); }
  .file-detail { padding:4px 12px 12px; border-top:1px dashed var(--line);
    overflow-x:auto; }
  .symbols { margin-top:6px; }
  .symbol { border-top:1px solid var(--line); padding:8px 0; }
  .symbol:first-child { border-top:0; }
  .symbol-head { display:flex; gap:8px; align-items:baseline; flex-wrap:wrap; }
  .symbol-head code { font-size:13px; }
  .symbol-head .conf { margin-left:auto; color:var(--dim); font-size:12px; }
  .symbol-meta { color:var(--dim); font-size:12px; margin-top:2px;
    overflow-wrap:break-word; }
  .tag { display:inline-block; margin:1px 3px 1px 0; padding:0 6px; border-radius:5px;
    font-size:11px; color:var(--mod); background:color-mix(in srgb, var(--mod) 14%, transparent); }
  .tag-added { color:var(--add); background:color-mix(in srgb, var(--add) 14%, transparent); }
  .tag-removed { color:var(--del); background:color-mix(in srgb, var(--del) 14%, transparent); }
  .tag-renamed, .tag-relocated { color:var(--ren);
    background:color-mix(in srgb, var(--ren) 14%, transparent); }
  .tag-extract, .tag-inline, .tag-wrapper { color:var(--mov);
    background:color-mix(in srgb, var(--mov) 14%, transparent); }
  .blocks, .warnings { margin:8px 0 0; padding-left:18px; }
  .blocks li, .warnings li { margin:2px 0; }
  .empty { grid-column:1/-1; padding:40px; text-align:center; color:var(--dim);
    border:1px dashed var(--line); border-radius:10px; }
  .cinema { position:fixed; inset:0; z-index:50; background:var(--bg); flex-direction:column; }
  .cinema:not([hidden]) { display:flex; }
  .cinema-bar { flex:none; min-height:48px; display:flex; align-items:center; gap:10px;
    padding:6px 12px; border-bottom:1px solid var(--line); background:var(--panel); flex-wrap:wrap; }
  .cinema-path { font-family:ui-monospace,Menlo,monospace; font-size:12.5px;
    overflow:hidden; text-overflow:ellipsis; white-space:nowrap; min-width:0; }
  .cinema-tag { flex:none; font-size:11px; text-transform:uppercase; letter-spacing:.04em;
    border:1px solid currentColor; border-radius:999px; padding:1px 8px; color:var(--mod); }
  .cinema-added { color:var(--add); } .cinema-deleted { color:var(--del); }
  .cinema-renamed, .cinema-renamed_and_moved { color:var(--ren); }
  .cinema-moved { color:var(--mov); }
  .cinema-nav, .cinema-close { flex:none; width:30px; height:30px; background:none; color:var(--fg);
    border:1px solid var(--line); border-radius:7px; cursor:pointer; font:inherit; }
  .cinema-nav:hover, .cinema-close:hover { background:var(--panel2); }
  .cinema-pos { flex:none; color:var(--dim); font-size:12px; min-width:48px; text-align:center; }
  .cinema-counts { flex:none; font-family:ui-monospace,Menlo,monospace; font-size:12px; }
  .cinema-hint { flex:none; margin-left:auto; color:var(--dim); font-size:11px; }
  .cinema-scroll { flex:1; min-height:0; display:flex; }
  .cinema-stage { flex:1; min-height:0; display:flex; gap:16px; padding:16px 20px; }
  .cine-col { flex:1 1 0; min-width:0; max-width:560px; display:flex; flex-direction:column;
    background:var(--panel); border:1px solid var(--line); border-radius:12px; overflow:hidden; }
  .cine-col h2 { margin:0; flex:none; padding:8px 12px; font-size:11px; font-weight:600;
    text-transform:uppercase; letter-spacing:.06em; color:var(--dim);
    border-bottom:1px solid var(--line); }
  .cine-body { min-height:0; overflow:auto; }
  .cine-lines { padding:6px 0; font-family:ui-monospace,Menlo,monospace;
    font-size:12px; line-height:1.55; }
  .line { display:flex; gap:8px; padding:0 10px; white-space:pre; border-left:3px solid transparent; }
  .line .ln { flex:none; width:34px; text-align:right; color:var(--dim); user-select:none; }
  .line .lt { min-width:0; white-space:pre-wrap; overflow-wrap:anywhere; }
  .line .kg { flex:none; width:14px; text-align:center; color:var(--kc,var(--dim)); font-weight:700; }
  .k-added { --kc:var(--add); border-left-color:var(--add); }
  .k-removed { --kc:var(--del); border-left-color:var(--del); }
  .k-relocated, .k-blockmove { --kc:var(--mov); border-left-color:var(--mov); }
  .k-renamed { --kc:var(--ren); border-left-color:var(--ren); }
  .k-signature, .k-body, .k-visibility, .k-reordered { --kc:var(--mod); border-left-color:var(--mod); }
  .k-reformatted { --kc:var(--dim); border-left-color:var(--dim); border-left-style:dashed; }
  .k-changed { --kc:var(--dim); }
  .line-added { background:color-mix(in srgb, var(--add) 12%, transparent); }
  .line-removed { background:color-mix(in srgb, var(--del) 12%, transparent); }
  .line-uncertain { background-image:repeating-linear-gradient(45deg, transparent 0 7px,
    color-mix(in srgb, var(--fg) 13%, transparent) 7px 8px); }
  .line.hl { background:color-mix(in srgb, var(--ren) 20%, transparent); }
  .line-context { color:var(--dim); }
  .line.inspan { color:var(--fg); }
  .gap { color:var(--dim); font-style:italic; }
  .gap .lt { white-space:normal; }
  .tok-kw { color:var(--syn-kw); } .tok-str { color:var(--syn-str); }
  .tok-num { color:var(--syn-num); } .tok-com { color:var(--syn-com); font-style:italic; }
  .tok-typ { color:var(--syn-typ); }
  .tok-name { text-decoration:underline; text-decoration-color:var(--ren);
    text-decoration-thickness:2px; text-underline-offset:2px; font-weight:700; }
  .wd-old { background:color-mix(in srgb, var(--del) 32%, transparent); font-weight:700; border-radius:2px; }
  .wd-new { background:color-mix(in srgb, var(--add) 32%, transparent); font-weight:700; border-radius:2px; }
  .cine-empty { padding:18px; color:var(--dim); }
  .cine-body .symbol { padding:8px 12px; }
  .cine-body .warnings { margin:8px 12px; }
  .cine-group { margin:0; padding:12px 12px 0; font-size:11px; font-weight:600;
    letter-spacing:.06em; text-transform:uppercase; color:var(--dim); }
  .entry { cursor:pointer; }
  .entry:hover, .entry.active-preview { background:var(--panel2); }
  .entry.pinned { box-shadow:inset 3px 0 0 var(--ren); }
  .cine-delta .symbol-more { display:none; }
  .cine-delta .symbol.expanded .symbol-more { display:block; }
  .symbol-more { color:var(--dim); font-size:12px; margin-top:4px; overflow-wrap:anywhere; }
  .simbar { height:6px; background:var(--line); border-radius:3px; overflow:hidden; margin:4px 0; }
  .simbar span { display:block; height:100%; background:var(--mod); }
  .xlink { background:none; border:1px solid var(--line); border-radius:5px; color:var(--ren);
    font:inherit; font-size:11px; padding:1px 6px; cursor:pointer; margin-left:6px; }
  .tag-reformatted { color:var(--dim); background:transparent; border:1px dashed var(--dim); }
  .conf-low { color:var(--mod); font-weight:600; }
  .ghost { opacity:.85; }
  .blocks li.entry { border-radius:5px; padding:2px 4px; }
  @media (max-width: 900px) {
    .cinema-scroll { overflow-y:auto; display:block; }
    .cinema-stage { flex-direction:column; height:auto; min-height:100%; }
    .cine-col { flex:none; height:55vh; max-width:none; }
    .cinema-hint, .cinema-counts { display:none; }
  }
  footer { padding:0 24px 24px; font-size:12px; }
</style>
</head>
<body>
<header>
  <div>
    <h1>Folder map</h1>
    <p id="subtitle" class="dim"></p>
  </div>
  <div id="summary" class="summary"></div>
</header>
<div class="toolbar">
  <input id="search" type="search" placeholder="Filter files or symbols…  ( / )" autocomplete="off">
  <select id="status">
    <option value="all">All statuses</option>
    <option value="added">Added</option>
    <option value="deleted">Deleted</option>
    <option value="modified">Modified</option>
    <option value="renamed">Renamed</option>
    <option value="moved">Moved</option>
  </select>
  <label><input type="checkbox" id="hide-skipped"> Hide unanalyzed</label>
  <button id="expand" type="button">Expand all</button>
  <button id="collapse" type="button">Collapse all</button>
  <div class="legend">
    <span class="add">added</span><span class="del">deleted</span>
    <span style="color:var(--mod)">modified</span>
    <span style="color:var(--ren)">renamed</span>
    <span style="color:var(--mov)">moved</span>
  </div>
</div>
<main id="map"></main>
<footer class="dim">Generated by semd from JSON schema v1 · click a folder to collapse ·
  click a file to expand · Review ⧉ opens the three-column review</footer>
<div id="cinema" class="cinema" hidden>
  <div class="cinema-bar">
    <span class="cinema-path"></span>
    <span class="cinema-tag"></span>
    <span class="cinema-counts"></span>
    <span class="cinema-hint">←/→ file · ↑/↓ symbol · Enter pin · Esc close</span>
    <button id="cinema-prev" class="cinema-nav" type="button" aria-label="Previous file">‹</button>
    <span class="cinema-pos"></span>
    <button id="cinema-next" class="cinema-nav" type="button" aria-label="Next file">›</button>
    <button id="cinema-close" class="cinema-close" type="button"
      aria-label="Close three-column view">✕</button>
  </div>
  <div class="cinema-scroll" id="cinema-scroll">
    <div class="cinema-stage" id="cinema-stage">
      <section class="cine-col cine-before"><h2>Before</h2>
        <div class="cine-body"></div></section>
      <section class="cine-col cine-delta"><h2>Changes</h2>
        <div class="cine-body"></div></section>
      <section class="cine-col cine-after"><h2>After</h2>
        <div class="cine-body"></div></section>
    </div>
  </div>
</div>
<script id="semd-data" type="application/json">__SEMD_DATA__</script>
<script>
(function () {
  "use strict";
  var data = JSON.parse(document.getElementById("semd-data").textContent);
  var esc = function (s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
    });
  };
  var pct = function (v) { return v == null ? "" : Math.round(v * 100) + "%"; };
  var label = function (k) { return String(k || "").replace(/_/g, " "); };
  var pathHtml = function (s) { return esc(s).split("/").join("/<wbr>"); };

  function symbolKinds(s) {
    var k = [];
    if (s.old === null || s.old === undefined) k.push("added");
    if (s.new === null || s.new === undefined) k.push("removed");
    if (s.name && s.name.from !== s.name.to) k.push("renamed");
    if (s.location && s.location.from_path !== s.location.to_path) k.push("relocated");
    if (s.signature) k.push("signature");
    if (s.body) k.push("body");
    if (s.reformatted) k.push("reformatted");
    if (s.order) k.push("reordered");
    if (s.visibility) k.push("visibility");
    (s.refactor || []).forEach(function (r) {
      var n = Object.keys(r)[0];
      if (n) k.push(n);
    });
    if (!k.length) k.push("changed");
    return k;
  }

  function primaryKind(s, f) {
    if (s.old === null || s.old === undefined) return "added";
    if (s.new === null || s.new === undefined) return "removed";
    // A symbol inside a renamed/moved file has differing paths too; that is
    // the file's move (already shown by the file chip), not this symbol's.
    var fileLevelMove = f && s.location &&
      s.location.from_path === (f.raw.old && f.raw.old.path) &&
      s.location.to_path === f.path && f.oldPath !== f.path;
    if (s.location && s.location.from_path !== s.location.to_path &&
        !fileLevelMove) return "relocated";
    if (s.name && s.name.from !== s.name.to) return "renamed";
    if (s.signature) return "signature";
    if (s.body) return "body";
    if (s.visibility) return "visibility";
    if (s.order) return "reordered";
    if (s.reformatted) return "reformatted";
    return "changed";
  }
  var GLYPH = { added: "+", removed: "−", relocated: "⇄", renamed: "→",
    signature: "§", body: "~", visibility: "◉", reordered: "↕",
    reformatted: "…", changed: "•", blockmove: "⇄" };
  function formatEvidence(e) {
    if (typeof e === "string") return e.replace(/_/g, " ");
    var k = Object.keys(e)[0], v = e[k] || {};
    if (k === "fuzzy") return "fuzzy " + pct(v.similarity);
    if (k === "chunk") return "chunk " + (v.lines || 0) + " lines";
    return k.replace(/_/g, " ");
  }
  function refactorText(r) {
    var k = Object.keys(r)[0], v = r[k] || {}, parts = [k];
    if (v.coverage != null) parts.push("coverage " + pct(v.coverage));
    if (v.confidence != null) parts.push(pct(v.confidence) + " confidence");
    var into = v.into || v.wraps;
    if (into) parts.push("→ " + (into.name || into.path || ""));
    if (v.from && v.from.length) parts.push("from " + v.from.map(function (x) {
      return x.name || x.path || "";
    }).join(", "));
    return parts.join(" · ");
  }
  function shortName(q) {
    var parts = String(q || "").split(/::|\\./).filter(Boolean);
    return parts.length ? parts[parts.length - 1] : "";
  }
  function findFileByPath(p) {
    return files.filter(function (x) {
      return x.path === p || (x.raw.old && x.raw.old.path === p);
    })[0];
  }
  var ghostMapCache = null;
  function ghostEntriesFor(f) {
    var oldPath = f.raw.old && f.raw.old.path;
    if (!oldPath) return [];
    if (!ghostMapCache) {
      ghostMapCache = {};
      files.forEach(function (g) {
        (g.symbols || []).forEach(function (s) {
          var loc = s.location;
          if (loc && loc.from_path !== loc.to_path && loc.to_path === g.path) {
            (ghostMapCache[loc.from_path] = ghostMapCache[loc.from_path] || [])
              .push({ sym: s, owner: g });
          }
        });
      });
    }
    return (ghostMapCache[oldPath] || []).filter(function (x) { return x.owner !== f; });
  }
  function paintEntries(f) {
    var list = [];
    (f.symbols || []).forEach(function (s) { list.push({ type: "sym", sym: s }); });
    ghostEntriesFor(f).forEach(function (g) {
      list.push({ type: "ghost", sym: g.sym, owner: g.owner });
    });
    ((f.raw && f.raw.block_moves) || []).forEach(function (b) {
      list.push({ type: "block", block: b });
    });
    return list;
  }
  function entrySpan(e, side, oldPath, newPath) {
    if (e.type === "block") {
      var b = e.block;
      if (side === "old" && b.from && b.from.path === oldPath) return b.from.span;
      if (side === "new" && b.to && b.to.path === newPath) return b.to.span;
      return null;
    }
    var loc = e.sym.location;
    if (!loc) return null;
    if (side === "old" && loc.from_path === oldPath) return loc.from_span;
    if (side === "new" && loc.to_path === newPath) return loc.to_span;
    return null;
  }
  function entryKind(e, f) {
    return e.type === "block" ? "blockmove" : primaryKind(e.sym, f);
  }
  function entryUncertain(e) {
    if (e.type === "block") return e.block.confidence != null && e.block.confidence < 1;
    return e.sym.confidence != null && e.sym.confidence < 1;
  }

  var files = (data.files || []).map(function (f) {
    var add = 0, del = 0;
    (f.hunks || []).forEach(function (h) {
      (h.lines || []).forEach(function (l) {
        if (l.kind === "added") add++;
        else if (l.kind === "removed") del++;
      });
    });
    var symbols = (f.symbols || []).map(function (s) {
      s.kinds = symbolKinds(s);
      return s;
    });
    var skipped = f.analysis && f.analysis.state !== "analyzed"
      ? (f.analysis.reason || f.analysis.message || f.analysis.state) : "";
    return {
      raw: f,
      path: (f.new && f.new.path) || (f.old && f.old.path) || "",
      oldPath: f.old && f.old.path,
      status: (f.status && f.status.kind) || "modified",
      similarity: f.status && f.status.similarity,
      add: add, del: del, symbols: symbols, skipped: skipped
    };
  });

  var root = { name: "", path: "", dirs: new Map(), files: [], depth: 0 };
  files.forEach(function (f) {
    var parts = f.path.split("/").filter(Boolean);
    var node = root;
    parts.slice(0, -1).forEach(function (part) {
      if (!node.dirs.has(part)) {
        node.dirs.set(part, {
          name: part,
          path: node.path ? node.path + "/" + part : part,
          dirs: new Map(), files: [], depth: node.depth + 1
        });
      }
      node = node.dirs.get(part);
    });
    node.files.push(f);
  });

  function stats(node) {
    if (node._s) return node._s;
    var s = { files: 0, add: 0, del: 0, symbols: 0, by: {} };
    node.files.forEach(function (f) {
      s.files++; s.add += f.add; s.del += f.del; s.symbols += f.symbols.length;
      s.by[f.status] = (s.by[f.status] || 0) + 1;
    });
    node.dirs.forEach(function (child) {
      var c = stats(child);
      s.files += c.files; s.add += c.add; s.del += c.del; s.symbols += c.symbols;
      Object.keys(c.by).forEach(function (k) { s.by[k] = (s.by[k] || 0) + c.by[k]; });
    });
    node._s = s;
    return s;
  }

  function folderHtml(node) {
    var s = stats(node);
    var sub = Array.from(node.dirs.values())
      .sort(function (a, b) { return a.name.localeCompare(b.name); })
      .map(folderHtml).join("");
    var body = sub + fileListHtml(node);
    return '<section class="folder" data-path="' + esc(node.path) + '">' +
      '<button class="folder-head" type="button" aria-expanded="true">' +
      '<span class="folder-name">' + esc(node.name) + "</span>" +
      '<span class="folder-stats">' + s.files + " file" + (s.files === 1 ? "" : "s") +
      ' · <span class="add">+' + s.add + '</span> <span class="del">−' + s.del + "</span>" +
      (s.symbols ? " · " + s.symbols + " symbols" : "") + "</span></button>" +
      '<div class="folder-body">' + body + "</div></section>";
  }

  function fileListHtml(node) {
    if (!node.files.length) return "";
    var rows = node.files.slice()
      .sort(function (a, b) { return a.path.localeCompare(b.path); })
      .map(fileHtml).join("");
    return '<ul class="files">' + rows + "</ul>";
  }

  function fileHtml(f) {
    var moved = f.oldPath && f.oldPath !== f.path
      ? ' <span class="old-path">← ' + pathHtml(f.oldPath) + "</span>" : "";
    var sim = f.similarity != null ? " " + pct(f.similarity) : "";
    var meta = [];
    if (f.skipped) meta.push('<span class="skipped">' + esc(f.skipped) + "</span>");
    if (f.symbols.length) meta.push("<span>" + f.symbols.length + " sym</span>");
    if (f.add || f.del) {
      meta.push('<span class="add">+' + f.add + '</span> <span class="del">−' + f.del + "</span>");
    }
    var search = (f.path + " " + f.symbols.map(function (s) {
      return (s.name ? s.name.from + " " + s.name.to : "");
    }).join(" ")).toLowerCase();
    return '<li class="file" data-status="' + esc(f.status) + '"' +
      (f.skipped ? ' data-skipped="1"' : "") +
      ' data-search="' + esc(search) + '" data-path="' + esc(f.path) + '">' +
      '<div class="file-row">' +
      '<button class="file-toggle" type="button" aria-expanded="false">' +
      '<span class="chip">' + esc(label(f.status)) + sim + "</span>" +
      '<span class="file-main"><span class="path" title="' + esc(f.path) + '">' +
      pathHtml(f.path) + moved + "</span>" +
      (meta.length ? '<span class="meta">' + meta.join("") + "</span>" : "") +
      "</span></button>" +
      '<button class="cinema-btn" type="button" title="Three-column review" ' +
      'aria-label="Open three-column review">Review ⧉</button></div>' +
      '<div class="file-detail" hidden>' + detailHtml(f) + "</div></li>";
  }

  function detailHtml(f, inCinema) {
    var raw = f.raw, parts = [];
    var oldPath = raw.old && raw.old.path;
    var P = paintEntries(f);
    var symEntries = P.map(function (e, i) { return { e: e, idx: i }; })
      .filter(function (x) {
        return x.e.type !== "block" && (inCinema || x.e.type !== "ghost");
      });
    var spanStart = function (x) {
      var sp = entrySpan(x.e, "new", oldPath, f.path) ||
        entrySpan(x.e, "old", oldPath, f.path);
      return sp ? sp.start : 0;
    };
    var groups = [
      ["Structural", ["added", "removed", "relocated", "renamed"]],
      ["Internal edits", ["signature", "body", "visibility", "reordered", "changed"]],
      ["Cosmetic only", ["reformatted"]]
    ];
    groups.forEach(function (g) {
      var rows = symEntries.filter(function (x) {
        return g[1].indexOf(entryKind(x.e, f)) !== -1;
      }).sort(function (a, b) { return spanStart(a) - spanStart(b) || a.idx - b.idx; });
      if (rows.length) {
        parts.push('<h3 class="cine-group">' + g[0] + " · " + rows.length + "</h3>" +
          '<div class="symbols">' + rows.map(function (x) {
            return symbolHtml(x.e, f, x.idx);
          }).join("") + "</div>");
      }
    });
    var blockEntries = P.map(function (e, i) { return { e: e, idx: i }; })
      .filter(function (x) { return x.e.type === "block"; });
    if (blockEntries.length) {
      parts.push('<h3 class="cine-group">Block moves</h3><ul class="blocks">' +
        blockEntries.map(function (x) {
          var b = x.e.block, from = b.from || {}, to = b.to || {};
          var other = null, line = null;
          if (from.path === oldPath && findFileByPath(to.path)) {
            other = to.path; line = to.span && to.span.start;
          } else if (to.path === f.path && findFileByPath(from.path)) {
            other = from.path; line = from.span && from.span.start;
          }
          return '<li class="entry" tabindex="0" data-paint="' + x.idx + '"><b>' +
            b.lines + " lines moved</b> " +
            esc(from.path) + ":" + (from.span ? from.span.start : "?") + "–" +
            (from.span ? from.span.end : "?") + " → " +
            esc(to.path) + ":" + (to.span ? to.span.start : "?") + "–" +
            (to.span ? to.span.end : "?") +
            (b.confidence != null && b.confidence < 1
              ? ' <span class="conf-low">inferred ' + pct(b.confidence) + "</span>" : "") +
            (other ? '<button type="button" class="xlink" data-open-path="' +
              esc(other) + '" data-line="' + (line || "") + '">⌖ ' + esc(other) +
              (line ? ":" + line : "") + "</button>" : "") + "</li>";
        }).join("") + "</ul>");
    }
    var warnings = raw.warnings || [];
    if (warnings.length) {
      parts.push('<ul class="warnings">' + warnings.map(function (w) {
        return "<li><code>" + esc(w.code) + "</code> " + esc(w.message) + "</li>";
      }).join("") + "</ul>");
    }
    if (!parts.length) parts.push('<p class="dim">No semantic detail for this file.</p>');
    return parts.join("");
  }

  function symbolHtml(entry, f, paintIdx) {
    var s = entry.sym;
    var from = s.name && s.name.from, to = s.name && s.name.to;
    var name = from && to && from !== to
      ? esc(from) + " → " + esc(to) : esc(to || from || "");
    var loc = "";
    if (s.location) {
      var fp = s.location.from_path, tp = s.location.to_path;
      var fs = s.location.from_span.start, ts = s.location.to_span.start;
      loc = pathHtml(fp) + ":" + fs;
      if (tp !== fp) loc += " → " + pathHtml(tp) + ":" + ts;
      else if (ts !== fs) loc += " → " + ts;
    }
    var bits = [];
    if (s.body) {
      bits.push("body " + pct(s.body.similarity) +
        ' (<span class="add">+' + s.body.added_lines + '</span> <span class="del">−' +
        s.body.removed_lines + "</span>)");
    }
    if (s.signature) bits.push("signature changed");
    if (s.reformatted) bits.push("reformatted");
    if (s.visibility) bits.push("visibility changed");
    if (s.order) bits.push("reordered");
    (s.refactor || []).forEach(function (r) {
      bits.push(esc(refactorText(r)) + " hint");
    });
    var ev = (s.evidence || []).map(formatEvidence).join(", ");
    var tags = (s.kinds || []).map(function (k) {
      return '<span class="tag tag-' + esc(k) + '">' + esc(k) + "</span>";
    }).join("");
    if (entry.type === "ghost") tags += '<span class="tag">moved out</span>';
    var xlink = "";
    if (s.location && s.location.from_path !== s.location.to_path) {
      var otherPath = null, otherLine = null;
      if (entry.type === "ghost") {
        otherPath = s.location.to_path; otherLine = s.location.to_span.start;
      } else if (s.location.from_path !== (f.raw.old && f.raw.old.path)) {
        otherPath = s.location.from_path; otherLine = s.location.from_span.start;
      }
      if (otherPath && findFileByPath(otherPath)) {
        xlink = '<button type="button" class="xlink" data-open-path="' +
          esc(otherPath) + '" data-line="' + (otherLine || "") + '">⌖ ' +
          esc(otherPath) + (otherLine ? ":" + otherLine : "") + "</button>";
      }
    }
    var more = [];
    if (s.signature) more.push('<span class="mono">' +
      esc(s.signature.from) + " → " + esc(s.signature.to) + "</span>");
    if (s.body) {
      var simPct = s.body.similarity == null ? 0 : Math.round(s.body.similarity * 100);
      more.push('<div class="simbar"><span style="width:' + simPct + '%"></span></div>' +
        pct(s.body.similarity) + " similar · +" + s.body.added_lines +
        " −" + s.body.removed_lines);
    }
    if (s.visibility) more.push("visibility " +
      esc(s.visibility.from) + " → " + esc(s.visibility.to));
    if (s.order) more.push("order " + ((s.order.from_index || 0) + 1) +
      " → " + ((s.order.to_index || 0) + 1));
    (s.refactor || []).forEach(function (r) { more.push(esc(refactorText(r))); });
    if (ev) more.push("evidence: " + esc(ev));
    return '<div class="symbol entry' + (entry.type === "ghost" ? " ghost" : "") +
      '" tabindex="0" data-paint="' + paintIdx + '"><div class="symbol-head">' + tags +
      "<code>" + name + "</code>" +
      (s.confidence != null && s.confidence < 1
        ? '<span class="conf-low">inferred</span>' : "") +
      '<span class="conf">' + pct(s.confidence) + "</span></div>" +
      (loc ? '<div class="symbol-meta mono">' + loc + xlink + "</div>" : xlink) +
      (bits.length ? '<div class="symbol-meta">' + bits.join(" · ") + "</div>" : "") +
      (more.length ? '<div class="symbol-more">' + more.map(function (m) {
        return "<div>" + m + "</div>";
      }).join("") + "</div>" : "") +
      "</div>";
  }

  // shortcut: per-line regex-free scanner, no multi-line string/comment state;
  // upgrade only if reviewers are misled by continuation lines.
  var KEYWORDS = {
    rust: "fn let mut pub struct enum impl trait for in if else match return use mod const static type where move ref dyn async await loop while break continue as crate self Self super unsafe extern true false i32 i64 u32 u64 usize f32 f64 bool str String Vec Option Result Some None Ok Err Box",
    go: "func var const type struct interface map chan go defer return if else for range switch case select break continue fallthrough package import true false nil append len make new string int int64 bool error",
    python: "def return if elif else for while class import from as pass break continue raise try except finally with lambda yield True False None and or not in is async await nonlocal global assert del print len range str int",
    typescript: "const let var function return if else for while class extends new import from export default async await try catch finally switch case break continue typeof instanceof in of true false null undefined this string number boolean any interface type enum readonly public private protected static abstract",
    javascript: "const let var function return if else for while class extends new import from export default async await try catch finally switch case break continue typeof instanceof in of true false null undefined this"
  };
  var KWSETS = {};
  Object.keys(KEYWORDS).forEach(function (k) {
    KWSETS[k] = {};
    KEYWORDS[k].split(" ").forEach(function (w) { KWSETS[k][w] = 1; });
  });
  function isWordChar(c) { return /[A-Za-z0-9_$]/.test(c); }
  function isDigit(c) { return c >= "0" && c <= "9"; }
  function tokenizeLine(text, lang) {
    text = String(text == null ? "" : text);
    var out = [], i = 0, kw = KWSETS[lang];
    while (i < text.length) {
      var c = text[i], j = i + 1, cls = "";
      if (lang === "python" && c === "#") {
        out.push({ t: text.slice(i), c: "tok-com" }); break;
      }
      if (kw && c === "/" && text[i + 1] === "/") {
        out.push({ t: text.slice(i), c: "tok-com" }); break;
      }
      if (kw && c === "/" && text[i + 1] === "*") {
        var endC = text.indexOf("*/", i + 2);
        j = endC === -1 ? text.length : endC + 2;
        out.push({ t: text.slice(i, j), c: "tok-com" }); i = j; continue;
      }
      var isQuote = c === '"' || c === "'" ||
        ((lang === "typescript" || lang === "javascript") && c === "`");
      if (kw && isQuote) {
        j = i + 1;
        while (j < text.length) {
          if (text.charCodeAt(j) === 92) { j += 2; continue; }
          if (text[j] === c) { j++; break; }
          j++;
        }
        if (lang === "rust" && c === "'" && j - i > 4) {
          out.push({ t: "'", c: "" }); i++; continue;
        }
        out.push({ t: text.slice(i, j), c: "tok-str" }); i = j; continue;
      }
      if (kw && isDigit(c)) {
        while (j < text.length && (isWordChar(text[j]) || text[j] === ".")) j++;
        out.push({ t: text.slice(i, j), c: "tok-num" }); i = j; continue;
      }
      if (isWordChar(c)) {
        while (j < text.length && isWordChar(text[j])) j++;
        var w = text.slice(i, j);
        if (kw && KWSETS[lang][w]) cls = "tok-kw";
        else if (kw && w.charAt(0) >= "A" && w.charAt(0) <= "Z") cls = "tok-typ";
        out.push({ t: w, c: cls }); i = j; continue;
      }
      if (c === " " || c === "\t") {
        while (j < text.length && (text[j] === " " || text[j] === "\t")) j++;
        out.push({ t: text.slice(i, j), c: "" }); i = j; continue;
      }
      out.push({ t: c, c: "" }); i = j;
    }
    return out;
  }
  function diffTokens(a, b) {
    if (a.length > 400 || b.length > 400) return null;
    var n = a.length, m = b.length, dp = [], i, j;
    for (i = 0; i <= n; i++) dp.push(new Array(m + 1).fill(0));
    for (i = n - 1; i >= 0; i--) for (j = m - 1; j >= 0; j--) {
      dp[i][j] = a[i].t === b[j].t ? dp[i + 1][j + 1] + 1 :
        Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
    var fa = a.map(function () { return false; });
    var fb = b.map(function () { return false; });
    i = 0; j = 0;
    while (i < n && j < m) {
      if (a[i].t === b[j].t) { i++; j++; }
      else if (dp[i + 1][j] >= dp[i][j + 1]) fa[i++] = true;
      else fb[j++] = true;
    }
    while (i < n) fa[i++] = true;
    while (j < m) fb[j++] = true;
    return { a: fa, b: fb };
  }
  function renderTokens(tokens, flags, wdClass, names) {
    return tokens.map(function (tok, i) {
      var cls = tok.c || "";
      if (names && names.indexOf(tok.t) !== -1) cls = (cls + " tok-name").trim();
      if (flags && flags[i]) cls = (cls + " " + wdClass).trim();
      return cls ? '<span class="' + cls + '">' + esc(tok.t) + "</span>" : esc(tok.t);
    }).join("");
  }

  function sidePane(f, side) {
    var oldPath = f.raw.old && f.raw.old.path, newPath = f.path;
    var P = paintEntries(f);
    var lang = f.raw.language || "";
    var spans = P.map(function (e) { return entrySpan(e, side, oldPath, newPath); });
    var lineObjs = [];
    (f.raw.hunks || []).forEach(function (h) {
      var hunkObjs = (h.lines || []).map(function (l) {
        return { kind: l.kind, text: l.text || "",
          oldNo: l.old_lineno, newNo: l.new_lineno, diffOld: null, diffNew: null };
      });
      var removedRun = [], addedRun = [];
      var flush = function () {
        if (removedRun.length && addedRun.length &&
            removedRun.length <= 4 && addedRun.length <= 4) {
          var n = Math.min(removedRun.length, addedRun.length);
          for (var k = 0; k < n; k++) {
            var ro = removedRun[k], rn = addedRun[k];
            if (ro.text.length > 1000 || rn.text.length > 1000) continue;
            var ta = tokenizeLine(ro.text, lang), tb = tokenizeLine(rn.text, lang);
            var d = diffTokens(ta, tb);
            if (!d) continue;
            ro.diffOld = { tokens: ta, flags: d.a };
            rn.diffNew = { tokens: tb, flags: d.b };
          }
        }
        removedRun = []; addedRun = [];
      };
      hunkObjs.forEach(function (lo) {
        if (lo.kind === "removed") {
          if (addedRun.length) flush();
          removedRun.push(lo);
        } else if (lo.kind === "added" && removedRun.length) { addedRun.push(lo); }
        else if (lo.kind !== "added") flush();
      });
      flush();
      lineObjs = lineObjs.concat(hunkObjs);
    });
    var recs = [];
    lineObjs.forEach(function (lo) {
      if (side === "old") {
        if (lo.kind === "added") return;
        recs.push({ no: lo.oldNo, text: lo.text, kind: lo.kind, lo: lo });
      } else {
        if (lo.kind === "removed") return;
        recs.push({ no: lo.newNo, text: lo.text, kind: lo.kind, lo: lo });
      }
    });
    if (!recs.length) {
      var msg = f.skipped ? "Not analyzed (" + f.skipped + ")."
        : side === "old"
          ? (f.status === "added" ? "New file — nothing before." : "No text on the base side.")
          : (f.status === "deleted" ? "File deleted — nothing after." : "No text on the head side.");
      return '<p class="cine-empty">' + esc(msg) + "</p>";
    }
    var hasSpans = spans.some(function (sp) { return !!sp; });
    var shown = recs.filter(function (r) {
      if (r.kind !== "context" || !hasSpans || r.no == null) return true;
      return spans.some(function (sp) {
        return sp && r.no >= sp.start - 3 && r.no <= sp.end + 3;
      });
    });
    var covering = function (r) {
      var out = [];
      if (r.no == null) return out;
      spans.forEach(function (sp, i) {
        if (sp && r.no >= sp.start && r.no <= sp.end) out.push(i);
      });
      out.sort(function (a, b) {
        var la = spans[a].end - spans[a].start, lb = spans[b].end - spans[b].start;
        return la - lb || a - b;
      });
      return out;
    };
    var seenPaint = {};
    shown.forEach(function (r) {
      var cov = covering(r);
      r.cov = cov;
      if (cov.length && !seenPaint[cov[0]]) {
        r.glyph = GLYPH[entryKind(P[cov[0]], f)] || "";
        cov.forEach(function (i) { seenPaint[i] = 1; });
      }
      var names = [];
      cov.forEach(function (i) {
        var e = P[i];
        if (e.type === "block" || !e.sym.name) return;
        if (e.sym.name.from === e.sym.name.to) return;
        var sp = spans[i];
        if (r.no == null || r.no < sp.start || r.no > sp.start + 2) return;
        names.push(shortName(side === "old" ? e.sym.name.from : e.sym.name.to));
      });
      r.names = names;
    });
    var gapHtml = function (n) {
      return '<div class="line gap"><span class="ln"></span><span class="kg"></span>' +
        '<span class="lt">⋮ ' + n + " unchanged lines omitted</span></div>";
    };
    var starts = spans.filter(Boolean).map(function (sp) { return sp.start; });
    var ends = spans.filter(Boolean).map(function (sp) { return sp.end; });
    var rows = [], prevNo = null;
    if (starts.length && shown.length && shown[0].no != null &&
        shown[0].no > Math.min.apply(null, starts)) {
      rows.push(gapHtml(shown[0].no - Math.min.apply(null, starts)));
    }
    shown.forEach(function (r) {
      if (prevNo != null && r.no != null && r.no > prevNo + 1) {
        rows.push(gapHtml(r.no - prevNo - 1));
      }
      if (r.no != null) prevNo = r.no;
      var inner = r.cov.length ? r.cov[0] : null;
      var cls = "line line-" + esc(r.kind);
      if (inner !== null) {
        cls += " k-" + entryKind(P[inner], f) + " inspan";
        if (entryUncertain(P[inner])) cls += " line-uncertain";
      }
      var content;
      if (side === "old" && r.lo.diffOld) {
        content = renderTokens(r.lo.diffOld.tokens, r.lo.diffOld.flags, "wd-old", r.names);
      } else if (side === "new" && r.lo.diffNew) {
        content = renderTokens(r.lo.diffNew.tokens, r.lo.diffNew.flags, "wd-new", r.names);
      } else if (KWSETS[lang]) {
        content = renderTokens(tokenizeLine(r.text, lang), null, "", r.names);
      } else {
        content = esc(r.text);
      }
      rows.push('<div class="' + cls + '" data-no="' + (r.no == null ? "" : r.no) + '"' +
        (r.cov.length ? ' data-paint="' + r.cov.join(",") + '"' : "") +
        '><span class="ln">' + (r.no == null ? "" : r.no) +
        '</span><span class="kg">' + esc(r.glyph || "") +
        '</span><span class="lt">' + content + "</span></div>");
    });
    if (ends.length && shown.length) {
      var lastNo = shown[shown.length - 1].no;
      if (lastNo != null && lastNo < Math.max.apply(null, ends)) {
        rows.push(gapHtml(Math.max.apply(null, ends) - lastNo));
      }
    }
    return '<div class="cine-lines">' + rows.join("") + "</div>";
  }

  var cinema = document.getElementById("cinema");
  var cineClose = document.getElementById("cinema-close");
  var cinePrev = document.getElementById("cinema-prev");
  var cineNext = document.getElementById("cinema-next");
  var currentFile = null, currentInvoker = null;
  var pinnedPaint = -1, previewPaint = -1;
  var paintLines = {};
  var orderedFiles = [];

  function buildPaintLines() {
    paintLines = {};
    cinema.querySelectorAll(".line[data-paint]").forEach(function (el) {
      el.dataset.paint.split(",").forEach(function (k) {
        (paintLines[k] = paintLines[k] || []).push(el);
      });
    });
  }

  function scrollElInto(body, el) {
    if (!el || !body) return;
    var br = body.getBoundingClientRect(), lr = el.getBoundingClientRect();
    var reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    body.scrollTo({
      top: body.scrollTop + (lr.top - br.top) - 24,
      behavior: reduced ? "auto" : "smooth"
    });
  }

  function highlightPaint(idx) {
    cinema.querySelectorAll(".line.hl").forEach(function (el) {
      el.classList.remove("hl");
    });
    if (idx == null || idx < 0) return;
    (paintLines[idx] || []).forEach(function (el) { el.classList.add("hl"); });
  }

  function cineEntries() {
    return Array.prototype.slice.call(cinema.querySelectorAll(".cine-delta .entry"));
  }

  function paintOfEntry(el) {
    return el && el.dataset.paint ? Number(el.dataset.paint) : -1;
  }

  function setEntryStates() {
    cineEntries().forEach(function (el) {
      var idx = paintOfEntry(el);
      el.classList.toggle("pinned", idx === pinnedPaint);
      el.classList.toggle("expanded", idx === pinnedPaint);
      el.classList.toggle("active-preview", idx === previewPaint && idx !== pinnedPaint);
    });
  }

  function showPaint(idx) {
    previewPaint = idx;
    highlightPaint(idx >= 0 ? idx : pinnedPaint);
    setEntryStates();
  }

  function clearPreview() {
    previewPaint = -1;
    highlightPaint(pinnedPaint);
    setEntryStates();
  }

  function scrollPaintTo(idx) {
    var seen = {};
    (paintLines[idx] || []).forEach(function (el) {
      var body = el.closest(".cine-body");
      if (!body || seen[body.className]) return;
      seen[body.className] = 1;
      scrollElInto(body, el);
    });
  }

  function pinPaint(idx, scroll) {
    pinnedPaint = pinnedPaint === idx ? -1 : idx;
    previewPaint = -1;
    highlightPaint(pinnedPaint);
    setEntryStates();
    if (scroll && pinnedPaint >= 0) scrollPaintTo(pinnedPaint);
  }

  function openFileByPath(path, line) {
    var target = findFileByPath(path);
    if (target) openCinema(target, currentInvoker, line ? Number(line) : null);
  }

  function openCinema(f, invoker, focusLine) {
    currentFile = f;
    currentInvoker = invoker || null;
    pinnedPaint = -1;
    previewPaint = -1;
    var shownPath = f.oldPath && f.oldPath !== f.path
      ? f.oldPath + " → " + f.path : f.path;
    cinema.querySelector(".cinema-path").textContent = shownPath;
    var tag = cinema.querySelector(".cinema-tag");
    tag.textContent = label(f.status) + (f.similarity != null ? " " + pct(f.similarity) : "");
    tag.className = "cinema-tag cinema-" + f.status;
    cinema.querySelector(".cinema-counts").innerHTML =
      '<span class="add">+' + f.add + '</span> <span class="del">−' + f.del + "</span>";
    var idx = orderedFiles.indexOf(f);
    cinema.querySelector(".cinema-pos").textContent =
      idx >= 0 ? (idx + 1) + " / " + orderedFiles.length : "";
    cinema.querySelector(".cine-before .cine-body").innerHTML = sidePane(f, "old");
    cinema.querySelector(".cine-delta .cine-body").innerHTML = detailHtml(f, true);
    cinema.querySelector(".cine-after .cine-body").innerHTML = sidePane(f, "new");
    cinema.hidden = false;
    document.body.style.overflow = "hidden";
    buildPaintLines();
    if (focusLine != null && isFinite(focusLine)) {
      var P = paintEntries(f), pinned = -1;
      for (var i = 0; i < P.length; i++) {
        var spN = entrySpan(P[i], "new", f.raw.old && f.raw.old.path, f.path);
        var spO = entrySpan(P[i], "old", f.raw.old && f.raw.old.path, f.path);
        if ((spN && focusLine >= spN.start && focusLine <= spN.end) ||
            (spO && focusLine >= spO.start && focusLine <= spO.end)) {
          pinned = i; break;
        }
      }
      if (pinned >= 0) pinPaint(pinned, true);
    }
    cineClose.focus();
  }

  function stepFile(dir) {
    if (!orderedFiles.length || !currentFile) return;
    var i = orderedFiles.indexOf(currentFile);
    if (i < 0) i = 0;
    var n = (i + dir + orderedFiles.length) % orderedFiles.length;
    openCinema(orderedFiles[n], currentInvoker);
  }

  function closeCinema() {
    cinema.hidden = true;
    document.body.style.overflow = "";
    if (currentInvoker && currentInvoker.focus) currentInvoker.focus();
  }

  cinePrev.addEventListener("click", function () { stepFile(-1); });
  cineNext.addEventListener("click", function () { stepFile(1); });
  cinema.addEventListener("mouseover", function (e) {
    var en = e.target.closest(".cine-delta .entry");
    if (en) showPaint(paintOfEntry(en));
  });
  cinema.addEventListener("mouseout", function (e) {
    var en = e.target.closest(".cine-delta .entry");
    if (en && !(e.relatedTarget && en.contains(e.relatedTarget))) clearPreview();
  });
  cinema.addEventListener("focusin", function (e) {
    var en = e.target.closest(".cine-delta .entry");
    if (!en) return;
    showPaint(paintOfEntry(en));
    cineEntries().forEach(function (x) { x.classList.remove("expanded"); });
    en.classList.add("expanded");
  });
  cinema.addEventListener("focusout", function (e) {
    var en = e.target.closest(".cine-delta .entry");
    if (en && !(e.relatedTarget && en.contains(e.relatedTarget))) setEntryStates();
  });
  cinema.addEventListener("click", function (e) {
    var xl = e.target.closest(".xlink");
    if (xl) { openFileByPath(xl.dataset.openPath, xl.dataset.line); return; }
    var en = e.target.closest(".cine-delta .entry");
    if (en) pinPaint(paintOfEntry(en), true);
  });
  cineClose.addEventListener("click", closeCinema);
  var map = document.getElementById("map");
  var cards = Array.from(root.dirs.values())
    .sort(function (a, b) { return a.name.localeCompare(b.name); })
    .map(folderHtml);
  if (root.files.length) {
    cards.push('<section class="folder"><button class="folder-head" type="button" ' +
      'aria-expanded="true"><span class="folder-name">(repo root)</span>' +
      '<span class="folder-stats">' + root.files.length + " files</span></button>" +
      '<div class="folder-body">' + fileListHtml(root) + "</div></section>");
  }
  map.innerHTML = cards.length ? cards.join("") :
    '<div class="empty">No changed files in this range.</div>';
  orderedFiles = Array.prototype.slice.call(map.querySelectorAll(".file")).map(function (el) {
    return files.filter(function (x) { return x.path === el.dataset.path; })[0];
  }).filter(Boolean);
  files.forEach(function (x) {
    if (orderedFiles.indexOf(x) === -1) orderedFiles.push(x);
  });

  var base = (data.base && (data.base.label || data.base.spec || data.base.commit)) || "base";
  var head = (data.head && (data.head.label || data.head.spec || data.head.commit)) || "head";
  document.getElementById("subtitle").textContent = base + " → " + head + "  ·  " +
    files.length + " file" + (files.length === 1 ? "" : "s");

  var sum = data.summary || {};
  var chips = [
    ["files", sum.files_changed != null ? sum.files_changed : files.length],
    ["lines", '<span class="add">+' + (sum.lines_added || 0) + '</span> <span class="del">−' +
      (sum.lines_removed || 0) + "</span>"],
    ["symbols", Object.keys(sum.symbols || {}).reduce(function (n, k) {
      return n + (sum.symbols[k] || 0);
    }, 0)],
    ["block moves", sum.block_moves || 0]
  ];
  document.getElementById("summary").innerHTML = chips.map(function (c) {
    return '<div class="stat"><span class="dim">' + c[0] + "</span> <b>" + c[1] + "</b></div>";
  }).join("");

  map.addEventListener("click", function (e) {
    var xl = e.target.closest(".xlink");
    if (xl) { openFileByPath(xl.dataset.openPath, xl.dataset.line); return; }
    var head2 = e.target.closest(".folder-head");
    if (head2) {
      var folder = head2.parentElement;
      var collapsed = folder.classList.toggle("collapsed");
      head2.setAttribute("aria-expanded", String(!collapsed));
      return;
    }
    var cineBtn = e.target.closest(".cinema-btn");
    if (cineBtn) {
      var li = cineBtn.closest(".file");
      var match = files.filter(function (x) { return x.path === li.dataset.path; })[0];
      if (match) openCinema(match, cineBtn);
      return;
    }
    var row = e.target.closest(".file-toggle");
    if (row) {
      var detail = row.closest(".file").querySelector(".file-detail");
      var open = detail.hidden;
      detail.hidden = !open;
      row.setAttribute("aria-expanded", String(open));
    }
  });

  function applyFilters() {
    var q = document.getElementById("search").value.trim().toLowerCase();
    var status = document.getElementById("status").value;
    var hideSkipped = document.getElementById("hide-skipped").checked;
    Array.from(map.querySelectorAll(".file")).forEach(function (el) {
      var ok = (!q || el.dataset.search.indexOf(q) !== -1) &&
        (status === "all" ||
          el.dataset.status === status ||
          (status === "moved" && el.dataset.status === "renamed_and_moved") ||
          (status === "renamed" && el.dataset.status === "renamed_and_moved")) &&
        (!hideSkipped || !el.dataset.skipped);
      el.classList.toggle("hidden", !ok);
    });
    var folders = Array.from(map.querySelectorAll(".folder")).reverse();
    folders.forEach(function (el) {
      var has = el.querySelector(".file:not(.hidden)");
      el.classList.toggle("hidden", !has);
    });
  }

  document.getElementById("search").addEventListener("input", applyFilters);
  document.getElementById("status").addEventListener("change", applyFilters);
  document.getElementById("hide-skipped").addEventListener("change", applyFilters);
  document.getElementById("expand").addEventListener("click", function () {
    map.querySelectorAll(".folder").forEach(function (el) {
      el.classList.remove("collapsed");
      var b = el.querySelector(".folder-head");
      if (b) b.setAttribute("aria-expanded", "true");
    });
  });
  document.getElementById("collapse").addEventListener("click", function () {
    map.querySelectorAll(".folder").forEach(function (el) {
      el.classList.add("collapsed");
      var b = el.querySelector(".folder-head");
      if (b) b.setAttribute("aria-expanded", "false");
    });
  });
  document.addEventListener("keydown", function (e) {
    if (!cinema.hidden) {
      if (e.key === "Escape") { closeCinema(); return; }
      if (e.key === "/") return;
      if (e.key === "ArrowLeft") { e.preventDefault(); stepFile(-1); return; }
      if (e.key === "ArrowRight") { e.preventDefault(); stepFile(1); return; }
      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        var list = cineEntries();
        if (!list.length) return;
        e.preventDefault();
        var cur = list.indexOf(document.activeElement);
        var nxt = e.key === "ArrowDown"
          ? list[(cur + 1) % list.length]
          : list[(cur <= 0 ? list.length : cur) - 1];
        nxt.focus();
        return;
      }
      if (e.key === "Enter" || e.key === " ") {
        var en = document.activeElement &&
          document.activeElement.closest(".cine-delta .entry");
        if (en) { e.preventDefault(); pinPaint(paintOfEntry(en), true); }
        return;
      }
      return;
    }
    if (e.key === "/" && document.activeElement !== document.getElementById("search")) {
      e.preventDefault();
      document.getElementById("search").focus();
    } else if (e.key === "Escape") {
      document.getElementById("search").value = "";
      applyFilters();
      document.getElementById("search").blur();
    }
  });
})();
</script>
</body>
</html>
"""

SELF_TEST = {
    "schema_version": 1,
    "base": {"label": "base"},
    "head": {"label": "head"},
    "summary": {
        "files_changed": 6,
        "files": {"added": 1, "deleted": 1, "modified": 3, "moved": 0, "renamed": 1},
        "symbols": {"renamed": 1, "relocated": 1, "reformatted": 1},
        "lines_added": 3,
        "lines_removed": 1,
        "block_moves": 1,
    },
    "files": [
        {
            "old": {"path": "src/old.rs"},
            "new": {"path": "src/new.rs"},
            "status": {"kind": "renamed", "similarity": 0.98},
            "language": "rust",
            "analysis": {"state": "analyzed"},
            "hunks": [{"old_start": 10, "old_lines": 4, "new_start": 14, "new_lines": 4,
                        "lines": [
                            {"kind": "removed", "old_lineno": 10, "new_lineno": None,
                             "text": "pub fn parse_jwt(token: &str) -> u32 {"},
                            {"kind": "added", "old_lineno": None, "new_lineno": 14,
                             "text": "pub fn parse_token(token: &str) -> bool {"},
                            {"kind": "removed", "old_lineno": 19, "new_lineno": None,
                             "text": "    validate(token);"},
                            {"kind": "added", "old_lineno": None, "new_lineno": 23,
                             "text": "    validate_strict(token);"},
                            {"kind": "context", "old_lineno": 28, "new_lineno": 32,
                             "text": "}"},
                        ]}],
            "symbols": [
                {
                    "old": 1, "new": 1,
                    "name": {"from": "parse_jwt", "to": "parse_token"},
                    "location": {
                        "from_path": "src/old.rs", "to_path": "src/new.rs",
                        "from_span": {"start": 10, "end": 29},
                        "to_span": {"start": 14, "end": 33},
                    },
                    "signature": {
                        "from": "fn parse_jwt(token: &str) -> u32",
                        "to": "fn parse_token(token: &str) -> bool",
                        "parameter_count_delta": 0,
                    },
                    "body": {"similarity": 0.87, "added_lines": 2, "removed_lines": 1},
                    "visibility": None, "order": None,
                    "reformatted": False, "refactor": [], "confidence": 0.87,
                    "evidence": [{"fuzzy": {"similarity": 0.87}}],
                },
                {
                    "old": 2, "new": 2,
                    "name": {"from": "impl Parser", "to": "impl Parser"},
                    "location": {
                        "from_path": "src/old.rs", "to_path": "src/new.rs",
                        "from_span": {"start": 5, "end": 40},
                        "to_span": {"start": 8, "end": 44},
                    },
                    "signature": None,
                    "body": {"similarity": 0.9, "added_lines": 5, "removed_lines": 5},
                    "visibility": None, "order": None,
                    "reformatted": False, "refactor": [], "confidence": 1.0,
                    "evidence": ["exact_name"],
                },
                {
                    "old": 3, "new": 3,
                    "name": {"from": "validate", "to": "validate"},
                    "location": {
                        "from_path": "src/old.rs", "to_path": "src/new.rs",
                        "from_span": {"start": 18, "end": 22},
                        "to_span": {"start": 21, "end": 25},
                    },
                    "signature": None, "body": None,
                    "visibility": {"from": "private", "to": "public"}, "order": None,
                    "reformatted": False, "refactor": [], "confidence": 1.0,
                    "evidence": ["exact_name"],
                },
                {
                    "old": 4, "new": 4,
                    "name": {"from": "MAX_RETRIES", "to": "MAX_RETRIES"},
                    "location": {
                        "from_path": "src/old.rs", "to_path": "src/new.rs",
                        "from_span": {"start": 50, "end": 52},
                        "to_span": {"start": 56, "end": 58},
                    },
                    "signature": None, "body": None, "visibility": None, "order": None,
                    "reformatted": True, "refactor": [], "confidence": 1.0,
                    "evidence": ["exact_name"],
                },
            ],
            "block_moves": [{
                "from": {"path": "src/old.rs", "span": {"start": 60, "end": 63}},
                "to": {"path": "src/new.rs", "span": {"start": 70, "end": 73}},
                "lines": 4, "confidence": 0.93,
            }],
            "warnings": [],
        },
        {
            "old": {"path": "src/dest.rs"},
            "new": {"path": "src/dest.rs"},
            "status": {"kind": "modified"},
            "language": "rust",
            "analysis": {"state": "analyzed"},
            "hunks": [{"old_start": 20, "old_lines": 1, "new_start": 20, "new_lines": 5,
                        "lines": [
                            {"kind": "added", "old_lineno": None, "new_lineno": 20,
                             "text": "fn helper() {}"},
                        ]}],
            "symbols": [{
                "old": 7, "new": 1,
                "name": {"from": "helper", "to": "helper"},
                "location": {
                    "from_path": "src/source.rs", "to_path": "src/dest.rs",
                    "from_span": {"start": 5, "end": 9},
                    "to_span": {"start": 20, "end": 24},
                },
                "signature": None, "body": None, "visibility": None, "order": None,
                "reformatted": False, "refactor": [], "confidence": 0.92,
                "evidence": [{"fuzzy": {"similarity": 0.92}}],
            }],
            "block_moves": [],
            "warnings": [],
        },
        {
            "old": {"path": "src/source.rs"},
            "new": {"path": "src/source.rs"},
            "status": {"kind": "modified"},
            "language": "rust",
            "analysis": {"state": "analyzed"},
            "hunks": [{"old_start": 5, "old_lines": 5, "new_start": 5, "new_lines": 0,
                        "lines": [
                            {"kind": "removed", "old_lineno": 5, "new_lineno": None,
                             "text": "fn helper() {}"},
                        ]}],
            "symbols": [],
            "block_moves": [],
            "warnings": [],
        },
        {
            "old": None,
            "new": {"path": "src/added.py"},
            "status": {"kind": "added"},
            "language": "python",
            "analysis": {"state": "analyzed"},
            "hunks": [{"old_start": 0, "old_lines": 0, "new_start": 1, "new_lines": 3,
                        "lines": [
                            {"kind": "added", "old_lineno": None, "new_lineno": 1,
                             "text": "def greet(): # hello"},
                        ]}],
            "symbols": [{
                "old": None, "new": 1,
                "name": {"from": "greet", "to": "greet"},
                "location": {
                    "from_path": "src/added.py", "to_path": "src/added.py",
                    "from_span": {"start": 1, "end": 3},
                    "to_span": {"start": 1, "end": 3},
                },
                "signature": None, "body": None, "visibility": None, "order": None,
                "reformatted": False, "refactor": [], "confidence": 1.0,
                "evidence": ["exact_name"],
            }],
            "block_moves": [],
            "warnings": [],
        },
        {
            "old": {"path": "src/gone.rs"},
            "new": None,
            "status": {"kind": "deleted"},
            "language": "rust",
            "analysis": {"state": "analyzed"},
            "hunks": [{"old_start": 1, "old_lines": 2, "new_start": 0, "new_lines": 0,
                        "lines": [
                            {"kind": "removed", "old_lineno": 1, "new_lineno": None,
                             "text": "fn obsolete() {}"},
                        ]}],
            "symbols": [{
                "old": 1, "new": None,
                "name": {"from": "obsolete", "to": "obsolete"},
                "location": {
                    "from_path": "src/gone.rs", "to_path": "src/gone.rs",
                    "from_span": {"start": 1, "end": 2},
                    "to_span": {"start": 1, "end": 2},
                },
                "signature": None, "body": None, "visibility": None, "order": None,
                "reformatted": False, "refactor": [], "confidence": 1.0,
                "evidence": ["exact_name"],
            }],
            "block_moves": [],
            "warnings": [],
        },
        {
            "old": {"path": "assets/logo.png"},
            "new": {"path": "assets/logo.png"},
            "status": {"kind": "modified"},
            "language": None,
            "analysis": {"state": "skipped", "reason": "binary"},
            "hunks": [],
            "symbols": [],
            "block_moves": [],
            "warnings": [],
        },
    ],
    "warnings": [],
}


def render(data):
    payload = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    return PAGE.replace("__SEMD_DATA__", payload.replace("<", "\\u003c"))


def load_json(source):
    text = sys.stdin.read() if source in (None, "-") else Path(source).read_text(encoding="utf-8")
    data = json.loads(text)
    if not isinstance(data, dict) or not isinstance(data.get("files"), list):
        raise SystemExit(
            "folder-map: expected `semd --json` output (missing files[]); "
            "run: semd <revspec> --json --no-pager"
        )
    return data


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json", nargs="?", help="semd JSON file, or - for stdin")
    parser.add_argument("-o", "--output", default="folder-map.html",
                        help="HTML output path (default: folder-map.html)")
    parser.add_argument("--self-test", action="store_true", help="check the renderer and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        page = render(SELF_TEST)
        assert 'id="semd-data"' in page
        assert "parse_token" in page and "MAX_RETRIES" in page
        assert "src/dest.rs" in page and "src/source.rs" in page
        assert "assets/logo.png" in page and "src/gone.rs" in page
        assert "Review ⧉" in page
        assert "data-paint" in page and "unchanged lines omitted" in page
        assert "tok-kw" in page and "wd-new" in page and "wd-old" in page
        assert "moved out" in page and "inferred" in page
        assert "simbar" in page and "tokenizeLine" in page
        assert len(page) > 4000
        print("folder-map: self-test ok")
        return 0

    data = load_json(args.json)
    out = Path(args.output)
    out.write_text(render(data), encoding="utf-8")
    summary = data.get("summary") or {}
    changed = summary.get("files_changed", len(data["files"]))
    print(f"folder-map: {changed} changed file(s) -> {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
