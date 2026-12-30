//! One explicit ProtoJSON codec for generated messages, including well-known
//! types and unknown numeric enums. Do not serialize these structs as plain JSON.
use prost::{Message, Name};
use prost_reflect::{DescriptorPool, DynamicMessage};
use serde_json::Value;
use std::sync::LazyLock;

static DESCRIPTORS: LazyLock<DescriptorPool> = LazyLock::new(|| {
    DescriptorPool::decode(include_bytes!("../generated/rust/contracts.binpb").as_ref())
        .expect("generated descriptor must be valid")
});

pub fn from_value<M: Message + Default + Name>(value: Value) -> Result<M, serde_json::Error> {
    let descriptor = DESCRIPTORS
        .get_message_by_name(&M::full_name())
        .expect("generated message must have a descriptor");
    let json = serde_json::to_vec(&value)?;
    let mut decoder = serde_json::Deserializer::from_slice(&json);
    let dynamic = DynamicMessage::deserialize(descriptor, &mut decoder)?;
    decoder.end()?;
    M::decode(dynamic.encode_to_vec().as_slice()).map_err(serde::de::Error::custom)
}

pub fn to_value<M: Message + Name>(message: &M) -> Result<Value, serde_json::Error> {
    let descriptor = DESCRIPTORS
        .get_message_by_name(&M::full_name())
        .expect("generated message must have a descriptor");
    let dynamic = DynamicMessage::decode(descriptor, message.encode_to_vec().as_slice())
        .map_err(serde::ser::Error::custom)?;
    serde_json::to_value(dynamic)
}
