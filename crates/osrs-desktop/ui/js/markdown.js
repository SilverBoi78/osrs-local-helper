// A small, safe Markdown renderer for chat answers: paragraphs, bullet and
// numbered lists, **bold**, *italic*, `code` and links. Everything is
// escaped first, so model output can never inject HTML. Links only open
// http(s) addresses, in the system browser.

const escape = (s) =>
  s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

function inline(text) {
  let out = escape(text);
  const links = [];
  const keep = (html) => {
    links.push(html);
    return `\u0000${links.length - 1}\u0000`;
  };
  // [label](https://...)
  out = out.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+(?:\([^\s)]*\)[^\s)]*)*)\)/g, (_, label, url) =>
    keep(`<a href="#" data-href="${url}">${label}</a>`),
  );
  // Bare links.
  out = out.replace(/https?:\/\/[^\s<]+/g, (match) => {
    const { url, rest } = trimUrl(match);
    return keep(`<a href="#" data-href="${url}">${shortUrl(url)}</a>`) + rest;
  });
  out = out
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>")
    .replace(/(^|[\s(])\*([^*\s][^*]*)\*(?=[\s.,;:!?)]|$)/g, "$1<em>$2</em>")
    .replace(/(^|[\s(])_([^_\s][^_]*)_(?=[\s.,;:!?)]|$)/g, "$1<em>$2</em>");
  return out.replace(/\u0000(\d+)\u0000/g, (_, i) => links[Number(i)]);
}

/** Split trailing punctuation off a bare link, keeping balanced brackets:
 * "…/Vorkath_(Toxic_blowpipe))." -> url "…/Vorkath_(Toxic_blowpipe)", rest ").". */
function trimUrl(url) {
  let rest = "";
  const count = (s, c) => s.split(c).length - 1;
  while (url.length) {
    const last = url.at(-1);
    const unbalanced = last === ")" && count(url, ")") > count(url, "(");
    if (".,;:!?]*".includes(last) || unbalanced) {
      rest = last + rest;
      url = url.slice(0, -1);
    } else break;
  }
  return { url, rest };
}

/** "https://oldschool.runescape.wiki/w/Vorkath" -> "wiki: Vorkath". */
function shortUrl(url) {
  const wiki = url.match(/^https:\/\/oldschool\.runescape\.wiki\/w\/(.+)$/);
  if (wiki) {
    try {
      return `wiki: ${decodeURIComponent(wiki[1]).replace(/_/g, " ").replace(/^Money making guide\//, "")}`;
    } catch {
      return url;
    }
  }
  return url.replace(/^https?:\/\//, "");
}

/** Markdown text to safe HTML. */
export function markdown(text) {
  const lines = String(text ?? "").replace(/\r/g, "").split("\n");
  const html = [];
  let list = null; // "ul" | "ol"
  let para = [];
  const flushPara = () => {
    if (para.length) html.push(`<p>${para.map(inline).join("<br>")}</p>`);
    para = [];
  };
  const closeList = () => {
    if (list) html.push(`</${list}>`);
    list = null;
  };
  for (const raw of lines) {
    const line = raw.trimEnd();
    const bullet = line.match(/^\s*[-*•]\s+(.*)$/);
    const numbered = line.match(/^\s*\d+[.)]\s+(.*)$/);
    const heading = line.match(/^#{1,6}\s+(.*)$/);
    if (bullet || numbered) {
      flushPara();
      const kind = bullet ? "ul" : "ol";
      if (list !== kind) {
        closeList();
        html.push(`<${kind}>`);
        list = kind;
      }
      html.push(`<li>${inline((bullet ?? numbered)[1])}</li>`);
    } else if (heading) {
      flushPara();
      closeList();
      html.push(`<p class="md-heading">${inline(heading[1])}</p>`);
    } else if (!line.trim()) {
      flushPara();
      closeList();
    } else {
      closeList();
      para.push(line.trim());
    }
  }
  flushPara();
  closeList();
  return html.join("");
}
