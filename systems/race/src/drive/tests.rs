use super::*;

#[test]
fn phase_transitions() {
    let p = DrivePhase::Holding;
    assert_eq!(p.next(DriveSignal::PlayerFinished), DrivePhase::Finishing);
    assert_eq!(p.next(DriveSignal::HoldOver), DrivePhase::Racing);
    assert_eq!(DrivePhase::Racing.next(DriveSignal::HoldOver), DrivePhase::Racing);
    assert_eq!(
        DrivePhase::Finishing.next(DriveSignal::End(DriveEnd::Finished)),
        DrivePhase::Ended(DriveEnd::Finished)
    );
    assert_eq!(
        DrivePhase::Ended(DriveEnd::Quit).next(DriveSignal::HoldOver),
        DrivePhase::Ended(DriveEnd::Quit)
    );
}
