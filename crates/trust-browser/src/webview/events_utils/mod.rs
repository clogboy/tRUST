// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT

// tRUST: url_event_util.rs removed; address-bar input goes through
// trust_privacy::resolve_input (private search, tracking parameters stripped).

mod key_event_util;
mod pointer_event_util;

pub use key_event_util::convert_slint_key_event_to_servo_input_event;
pub use pointer_event_util::convert_slint_pointer_event_to_servo_input_event;
