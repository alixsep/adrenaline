use std::time::Duration;

use ureq::Agent;

const CLIENT: &str = "music-player/1.0";
const PATIENCE: Duration = Duration::from_secs(15);

pub fn agent() -> Agent {
    patient_agent(PATIENCE)
}

/// For whatever takes longer than an answer in words.
pub fn patient_agent(patience: Duration) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(patience))
        .timeout_connect(Some(PATIENCE))
        .user_agent(CLIENT)
        .build()
        .into()
}
