/* Kinetic cards v2: instant preview in the editor. Loads kinetic-preview.wasm (the crate's own
 * renderer, checker and picker, compiled to WebAssembly) and answers in about a millisecond, so
 * the preview redraws on every keystroke, pick, move or colour change. Saving still goes
 * through PUT /api/kinetic/cards/{id}/content, which checks everything again on the server.
 *
 *   KineticPreview.load("/k/_kc/kinetic-preview.wasm").then(function (kp) {
 *     var r = kp.call({ op: "view", content: card, cards: [...], campaigns: [...] | null });
 *     // r.html (the page), r.entries (editor list), r.groups (picker), r.warnings, r.content
 *   });
 */
(function (root) {
  "use strict";
  function fromBase64(s) {
    var bin = atob(s), u = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
    return u;
  }
  function load(src) {
    var bytes = typeof src === "string" ? fetch(src).then(function (r) { return r.arrayBuffer(); }) : Promise.resolve(src);
    return bytes.then(function (b) { return WebAssembly.instantiate(b, {}); }).then(function (m) {
      var x = m.instance.exports, enc = new TextEncoder(), dec = new TextDecoder();
      return {
        call: function (req) {
          var b = enc.encode(JSON.stringify(req));
          var p = x.kc_alloc(b.length);
          new Uint8Array(x.memory.buffer, p, b.length).set(b);
          var o = x.kc_call(p, b.length);
          x.kc_free(p, b.length);
          return JSON.parse(dec.decode(new Uint8Array(x.memory.buffer, o, x.kc_out_len())));
        }
      };
    });
  }
  root.KineticPreview = { load: load, fromBase64: fromBase64 };
})(typeof window !== "undefined" ? window : this);
