// Message shapes shared with the engine. Source of truth:
// crates/trust-protocol/src/lib.rs. Change both together.
//
// Commands (UI -> engine), each an object with a "type":
//   { type: "ready" }
//   { type: "navigate", input: string }      URL or search terms
//   { type: "back" } | { type: "forward" } | { type: "reload" } | { type: "stop" }
//   { type: "set_shields_for_site", enabled: boolean }
//
// Events (engine -> UI):
//   { type: "state", url, title, loading, can_go_back, can_go_forward,
//     blocked, shields_enabled }

/**
 * @typedef {{type:"ready"} | {type:"navigate", input:string} | {type:"back"}
 *   | {type:"forward"} | {type:"reload"} | {type:"stop"}
 *   | {type:"set_shields_for_site", enabled:boolean}} Command
 * @typedef {{type:"state", url:string, title:string, loading:boolean,
 *   can_go_back:boolean, can_go_forward:boolean, blocked:number,
 *   shields_enabled:boolean}} StateEvent
 */

// Must equal CHROME_HEIGHT in trust-protocol.
var CHROME_HEIGHT = 48;
