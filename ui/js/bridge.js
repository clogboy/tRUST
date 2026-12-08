// The only file that knows how UI and engine talk. app.js just calls
// trust.send(command) and listens with trust.onEvent(fn).
//
// Inside tRUST (index.html?host=trust): commands go out as requests to
// https://trust.ipc/, which the engine intercepts; events come in when the
// engine runs window.trust.receive(event).
//
// Anywhere else (open index.html in Edge/Chrome/Firefox): a mock engine
// answers, so the UI can be built and tested without Rust.

(function () {
  var listeners = [];
  var isReal = new URLSearchParams(location.search).get("host") === "trust";

  function dispatch(event) {
    listeners.forEach(function (fn) { fn(event); });
  }

  function sendReal(command) {
    var url = "https://trust.ipc/?msg=" + encodeURIComponent(JSON.stringify(command));
    return fetch(url).then(function (r) { return r.json(); });
  }

  // ---- Mock engine: imitates the Rust side for local development ----
  var mock = {
    history: ["https://servo.org/"],
    index: 0,
    shields: true,
    state: function (loading) {
      var url = this.history[this.index];
      return {
        type: "state",
        url: url,
        title: new URL(url).hostname,
        loading: !!loading,
        can_go_back: this.index > 0,
        can_go_forward: this.index < this.history.length - 1,
        blocked: this.shields ? Math.floor(Math.random() * 40) : 0,
        shields_enabled: this.shields,
      };
    },
    resolve: function (input) {
      input = input.trim();
      if (/^[a-z]+:\/\//i.test(input)) return input;
      if (!/\s/.test(input) && input.indexOf(".") > 0) return "https://" + input + "/";
      return "https://duckduckgo.com/html/?q=" + encodeURIComponent(input).replace(/%20/g, "+");
    },
    load: function () {
      var self = this;
      window.trust.receive(self.state(true));
      setTimeout(function () { window.trust.receive(self.state(false)); }, 600);
    },
    handle: function (c) {
      switch (c.type) {
        case "navigate":
          this.history = this.history.slice(0, this.index + 1);
          this.history.push(this.resolve(c.input));
          this.index++;
          this.load();
          break;
        case "back": if (this.index > 0) { this.index--; this.load(); } break;
        case "forward": if (this.index < this.history.length - 1) { this.index++; this.load(); } break;
        case "reload": this.load(); break;
        case "set_shields_for_site": this.shields = c.enabled; this.load(); break;
        case "ready": window.trust.receive(this.state(false)); break;
      }
      return Promise.resolve({ ok: true });
    },
  };

  window.trust = {
    isReal: isReal,
    /** @param {Command} command */
    send: function (command) {
      if (window.trustDev) window.trustDev.log("→ " + JSON.stringify(command));
      return isReal ? sendReal(command) : mock.handle(command);
    },
    onEvent: function (fn) { listeners.push(fn); },
    /** Called by the engine. */
    receive: function (event) {
      if (window.trustDev) window.trustDev.log("← " + JSON.stringify(event));
      dispatch(event);
    },
    /** Called by the engine on Ctrl+L. */
    focusAddressBar: function () {
      var input = document.getElementById("address");
      input.focus();
      input.select();
    },
  };
})();
