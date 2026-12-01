//! Live `PowerSuit`, `FlightJetPack`, `LotusVehicleAvatar` & action sensing seam (Ticket #64).

use wf_proto::CapabilitySnapshot;

pub fn default_capability_snapshot(in_operator: bool, frame_energy: f32) -> CapabilitySnapshot {
    CapabilitySnapshot {
        vehicle: if in_operator { wf_proto::VehicleKind::Operator } else { wf_proto::VehicleKind::None },
        frame_energy,
        ..CapabilitySnapshot::default()
    }
}
