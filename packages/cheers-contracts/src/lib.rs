//! Generated transport types. Business models and permissions remain in Gateway.
pub mod chat {
    pub mod v2 {
        include!("../generated/rust/cheers.chat.v2.rs");
    }
    pub mod v1 {
        include!("../generated/rust/cheers.chat.v1.rs");
    }
}
pub mod testing {
    pub mod v1 {
        include!("../generated/rust/cheers.testing.v1.rs");
    }
}

pub mod protojson;
