//! In-process subscriptions. User code runs after the publisher returns.
use js_sys::{Array, Function, Uint8Array};
use nazo_state::pubsub;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = queueMicrotask)]
    fn queue_microtask(callback: &Function);
}

#[wasm_bindgen]
#[derive(Default)]
pub struct PubSub(pubsub::PubSub);

#[wasm_bindgen]
impl PubSub {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drain tryRecv() until undefined on each notification.
    pub fn subscriber(&self, byte_budget: usize, notify: Option<Function>) -> Subscription {
        Subscription(self.0.subscriber(byte_budget, move || {
            if let Some(callback) = &notify {
                queue_microtask(callback);
            }
        }))
    }

    pub fn publish(&self, channel: &[u8], payload: &[u8]) -> usize {
        self.0.publish(channel, payload)
    }
}

#[wasm_bindgen]
pub struct Subscription(pubsub::Subscription);

#[wasm_bindgen]
impl Subscription {
    pub fn subscribe(&mut self, channel: &[u8]) -> usize {
        self.0.subscribe(channel)
    }

    pub fn psubscribe(&mut self, pattern: &[u8]) -> usize {
        self.0.psubscribe(pattern)
    }

    pub fn unsubscribe(&mut self, channel: &[u8]) -> usize {
        self.0.unsubscribe(channel)
    }

    pub fn punsubscribe(&mut self, pattern: &[u8]) -> usize {
        self.0.punsubscribe(pattern)
    }

    #[wasm_bindgen(js_name = tryRecv, unchecked_return_type = "[Uint8Array, Uint8Array, Uint8Array | undefined] | undefined")]
    pub fn try_recv(&self) -> Result<Option<Array>, JsError> {
        Ok(self.0.try_recv()?.map(|msg| {
            Array::of3(
                &Uint8Array::from(msg.channel.as_ref()),
                &Uint8Array::from(msg.payload.as_ref()),
                &msg.pattern.as_deref().map(Uint8Array::from).into(),
            )
        }))
    }
}
