// Minimal standalone renderer for the exported UI mockups.
// Supports: <x-dc>, <helmet>, {{ path }} holes, <sc-if value>, <sc-for list as>, onClick handlers,
// and an optional <script data-dc-script> defining `class Component extends DCLogic`.
class DCLogic {
  constructor(props) { this.props = props || {}; this.state = {}; }
  setState(patch) { Object.assign(this.state, patch); this._render && this._render(); }
  renderVals() { return {}; }
}

(function () {
  const HOLE = /\{\{\s*([^}]+?)\s*\}\}/g;
  const lookup = (expr, scope) => {
    if (expr === 'true') return true;
    if (expr === 'false') return false;
    return expr.split('.').reduce((o, k) => (o == null ? undefined : o[k]), scope);
  };
  const single = (v) => { const m = /^\s*\{\{\s*([^}]+?)\s*\}\}\s*$/.exec(v); return m && m[1]; };
  const fill = (s, scope) => s.replace(HOLE, (_, e) => { const v = lookup(e, scope); return v == null ? '' : v; });

  function process(parent, scope) {
    for (const node of Array.from(parent.childNodes)) {
      if (node.nodeType === 3) { if (node.data.includes('{{')) node.data = fill(node.data, scope); continue; }
      if (node.nodeType !== 1) continue;
      const tag = node.tagName.toLowerCase();
      if (tag === 'sc-if') {
        const show = lookup(single(node.getAttribute('value')) || 'false', scope);
        if (show) { process(node, scope); node.replaceWith(...node.childNodes); } else node.remove();
        continue;
      }
      if (tag === 'sc-for') {
        const list = lookup(single(node.getAttribute('list')) || '', scope) || [];
        const as = node.getAttribute('as') || 'item';
        for (const item of list) {
          const frag = document.createDocumentFragment();
          node.childNodes.forEach((c) => frag.appendChild(c.cloneNode(true)));
          process(frag, Object.assign({}, scope, { [as]: item }));
          node.before(frag);
        }
        node.remove();
        continue;
      }
      for (const attr of Array.from(node.attributes)) {
        if (attr.name.startsWith('hint-')) { node.removeAttribute(attr.name); continue; }
        if (!attr.value.includes('{{')) continue;
        const one = single(attr.value);
        if (attr.name.startsWith('on')) {
          const fn = one && lookup(one, scope);
          node.removeAttribute(attr.name);
          if (typeof fn === 'function') node.addEventListener(attr.name.slice(2), fn);
        } else if (one && typeof lookup(one, scope) === 'boolean') {
          if (lookup(one, scope)) node.setAttribute(attr.name, ''); else node.removeAttribute(attr.name);
        } else node.setAttribute(attr.name, fill(attr.value, scope));
      }
      process(node, scope);
    }
  }

  document.addEventListener('DOMContentLoaded', () => {
    const host = document.querySelector('x-dc');
    if (!host) return;
    const helmet = host.querySelector('helmet');
    if (helmet) { document.head.append(...helmet.childNodes); helmet.remove(); }
    const tpl = document.createElement('template');
    tpl.innerHTML = host.innerHTML;
    const mount = document.createElement('div');
    host.replaceWith(mount);

    const src = document.querySelector('script[data-dc-script]');
    const Comp = src ? new Function('DCLogic', src.textContent + '\nreturn Component;')(DCLogic) : DCLogic;
    const inst = new Comp({});
    inst._render = () => {
      const frag = tpl.content.cloneNode(true);
      process(frag, inst.renderVals() || {});
      mount.replaceChildren(frag);
    };
    inst._render();
  });
})();
