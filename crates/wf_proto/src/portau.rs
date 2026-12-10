//! Wire DTOs for the **Portau** ("Порто") card minigame solver, CV status, and ESP hints (ADR-0032).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortauMode {
    #[default]
    Off,
    Advisor,
    Autoplay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortauSlotDto {
    #[default]
    Empty,
    Normal,
    Joker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortauMoveKindDto {
    Place,
    StealJoker,
    SwapOne,
    SwapAll,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortauMoveDto {
    pub kind: PortauMoveKindDto,
    pub hand_idx: Option<u8>,
    pub slot: Option<u8>,
    pub card_label: String,
    pub slot_label: String,
    pub immediate_pts: i16,
    pub expected_value: f32,
    pub win_prob: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortauForecastStepDto {
    pub my_turn: bool,
    pub kind: PortauMoveKindDto,
    pub card_label: String,
    pub slot_label: String,
    pub immediate_pts: i16,
    pub score_after: [i16; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortauEspHintDto {
    pub kind: PortauMoveKindDto,
    pub from_x: f32,
    pub from_y: f32,
    pub to_x: f32,
    pub to_y: f32,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PortauStateDto {
    pub mode: PortauMode,
    pub detected: bool,
    pub status: String,
    pub board: [PortauSlotDto; 13],
    pub my_hand: [String; 4],
    pub opp_hand: [String; 4],
    pub my_score: i16,
    pub opp_score: i16,
    pub my_turn: bool,
    pub my_swaps_left: u8,
    pub opp_swaps_left: u8,
    pub deck_remaining: u16,
    pub manual_override: bool,
    pub depth_reached: u8,
    pub nodes_searched: u64,
    pub solve_ms: u64,
    pub best_move: Option<PortauMoveDto>,
    pub ranked_moves: Vec<PortauMoveDto>,
    pub forecast: Vec<PortauForecastStepDto>,
    pub esp_hint: Option<PortauEspHintDto>,
    pub last_error: Option<String>,
    pub last_debug_path: Option<String>,
}

impl Default for PortauStateDto {
    fn default() -> Self {
        Self {
            mode: PortauMode::Off,
            detected: false,
            status: "Выключено".to_owned(),
            board: [PortauSlotDto::Empty; 13],
            my_hand: [
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
            ],
            opp_hand: [
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
            ],
            my_score: 0,
            opp_score: 0,
            my_turn: false,
            my_swaps_left: 4,
            opp_swaps_left: 4,
            deck_remaining: 56,
            manual_override: false,
            depth_reached: 0,
            nodes_searched: 0,
            solve_ms: 0,
            best_move: None,
            ranked_moves: Vec::new(),
            forecast: Vec::new(),
            esp_hint: None,
            last_error: None,
            last_debug_path: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PortauModeRequest {
    pub mode: PortauMode,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PortauOverrideRequest {
    pub clear: bool,
    pub board: Option<[PortauSlotDto; 13]>,
    pub my_hand: Option<[String; 4]>,
    pub opp_hand: Option<[String; 4]>,
    pub my_score: Option<i16>,
    pub opp_score: Option<i16>,
    pub my_turn: Option<bool>,
    pub my_swaps_left: Option<u8>,
    pub opp_swaps_left: Option<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portau_state_and_requests_roundtrip() {
        let mut st = PortauStateDto::default();
        st.mode = PortauMode::Advisor;
        st.detected = true;
        st.board[7] = PortauSlotDto::Joker;
        st.my_hand = ["8".into(), "A".into(), "JOKER".into(), "7".into()];
        st.esp_hint = Some(PortauEspHintDto {
            kind: PortauMoveKindDto::StealJoker,
            from_x: 0.45,
            from_y: 0.86,
            to_x: 0.57,
            to_y: 0.50,
            label: "Захват JOKER (8)".into(),
            detail: "Шанс 78% · EV +32.5".into(),
        });

        let json = serde_json::to_string(&st).unwrap();
        let decoded: PortauStateDto = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, st);

        let mode_req: PortauModeRequest = serde_json::from_str(r#"{"mode":"autoplay"}"#).unwrap();
        assert_eq!(mode_req.mode, PortauMode::Autoplay);
    }
}
