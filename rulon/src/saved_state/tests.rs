use std::sync::Arc;

use kbus::{Rail, bitvec::prelude::*};
use rstest::rstest;
use tempfile::{TempDir, tempdir};
use tokio::{
    sync::mpsc::{UnboundedSender, unbounded_channel},
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::*;
use crate::{
    config::{LightConfig, SwitchConfig},
    devices::{covers::Covers, switches::Switches},
    kbus::Snapshot,
};

const SAVED_AT: u64 = 1_800_000_000;

fn light(output: usize, max_outage_minutes: Option<u32>) -> LightConfig {
    LightConfig {
        id: format!("light_{output}"),
        name: "Light".to_owned(),
        area: None,
        enabled: true,
        output,
        input: None,
        max_outage_minutes,
        power_watts: None,
        power_multiplier: None,
        note: None,
    }
}

#[rstest]
#[case::always(None, 1_000_000, true)]
#[case::always_with_unknown_outage(None, -1, true)]
#[case::shorter(Some(5), 299, true)]
#[case::equal(Some(5), 300, true)]
#[case::longer(Some(5), 301, false)]
#[case::unknown_outage(Some(5), -1, false)]
#[case::never(Some(0), 0, false)]
fn light_returns_after_an_allowed_outage(
    #[case] max_outage_minutes: Option<u32>,
    #[case] outage: i64,
    #[case] expected: bool,
) {
    let state = SavedState {
        saved_at: SAVED_AT,
        outputs_on: vec![3],
    };
    let devices = DevicesConfig {
        lights: vec![light(3, max_outage_minutes)],
        ..DevicesConfig::default()
    };
    let mut outputs = bitbox![u8, Lsb0; 0; 8];
    let now = UNIX_EPOCH + Duration::from_secs(SAVED_AT.checked_add_signed(outage).unwrap());

    state.restore(now, &devices, &mut outputs);

    assert_eq!(outputs[3], expected);
}

#[test]
fn only_enabled_lights_that_were_on_return() {
    let state = SavedState {
        saved_at: SAVED_AT,
        // Output 4 belongs to a switch, output 5 to no device and output 90 does
        // not exist.
        outputs_on: vec![1, 2, 4, 5, 90],
    };
    let mut disabled = light(2, None);
    disabled.enabled = false;
    let devices = DevicesConfig {
        lights: vec![light(1, None), disabled, light(3, None)],
        switches: vec![SwitchConfig {
            id: "heating".to_owned(),
            name: "Heating".to_owned(),
            area: None,
            enabled: true,
            output: 4,
            request_valid_minutes: None,
            max_on_minutes: None,
            pause_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        }],
        ..DevicesConfig::default()
    };
    let mut outputs = bitbox![u8, Lsb0; 0; 8];

    state.restore(UNIX_EPOCH, &devices, &mut outputs);

    assert_eq!(outputs.iter_ones().collect::<Vec<_>>(), [1]);
}

#[test]
fn saved_state_replaces_the_file() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("state.toml");
    fs::write(&path, "previous contents").unwrap();
    let mut outputs = bitbox![u8, Lsb0; 0; 90];
    outputs.set(3, true);
    outputs.set(89, true);
    let time = UNIX_EPOCH + Duration::from_secs(SAVED_AT);

    SavedState::new(time, &outputs).save(&path).unwrap();

    let expected = SavedState {
        saved_at: SAVED_AT,
        outputs_on: vec![3, 89],
    };
    assert_eq!(SavedState::load(&path), Some(expected));
}

#[rstest]
#[case::empty("")]
#[case::cut("saved_at = 1800000000\noutputs_on = [3, ")]
#[case::negative_output("saved_at = 1800000000\noutputs_on = [-3]")]
fn damaged_file_is_ignored(#[case] contents: &str) {
    let directory = tempdir().unwrap();
    let path = directory.path().join("state.toml");
    fs::write(&path, contents).unwrap();

    assert_eq!(SavedState::load(&path), None);
}

#[test]
fn missing_file_is_ignored() {
    let directory = tempdir().unwrap();

    assert_eq!(SavedState::load(&directory.path().join("state.toml")), None);
}

/// Saving of an application that has 8 outputs and a light on output 3.
///
/// Tests run with a paused clock, which moves on only when all tasks wait.
struct Fixture {
    devices: Arc<DevicesConfig>,
    snapshot_tx: UnboundedSender<Snapshot>,
    saving: JoinHandle<()>,
    directory: TempDir,
}

impl Fixture {
    async fn new(max_outage_minutes: Option<u32>) -> Fixture {
        let directory = tempdir().unwrap();
        let devices = Arc::new(DevicesConfig {
            lights: vec![light(3, max_outage_minutes)],
            ..DevicesConfig::default()
        });
        let (command_tx, _) = unbounded_channel();
        let (snapshot_tx, snapshots) = unbounded_channel();
        snapshot_tx.send(snapshot(&devices, &[], &[])).unwrap();
        let rail = Rail::from_modules([]).unwrap();
        let app = App::start(rail, PathBuf::new(), command_tx, snapshots)
            .await
            .unwrap();
        let saving = tokio::spawn(follow(directory.path().join("state.toml"), app));
        Fixture {
            devices,
            snapshot_tx,
            saving,
            directory,
        }
    }

    /// Reports these active inputs and outputs, like the K-Bus loop.
    fn report(&self, inputs: &[usize], outputs: &[usize]) {
        self.snapshot_tx
            .send(snapshot(&self.devices, inputs, outputs))
            .unwrap();
    }

    /// Waits and returns the outputs from the file if it has been written since
    /// the last call.
    async fn written_after(&self, time: Duration) -> Option<Vec<usize>> {
        sleep(time).await;
        self.take_file()
    }

    fn take_file(&self) -> Option<Vec<usize>> {
        let path = self.directory.path().join("state.toml");
        let state = SavedState::load(&path)?;
        fs::remove_file(path).unwrap();
        Some(state.outputs_on)
    }
}

fn snapshot(devices: &Arc<DevicesConfig>, inputs: &[usize], outputs: &[usize]) -> Snapshot {
    let image = |active: &[usize]| {
        let mut image = bitbox![u8, Lsb0; 0; 8];
        for &number in active {
            image.set(number, true);
        }
        image
    };
    Snapshot {
        inputs: image(inputs),
        outputs: image(outputs),
        devices: devices.clone(),
        switches: Switches::default(),
        covers: Covers::default(),
    }
}

const MOMENT: Duration = Duration::from_secs(1);

#[tokio::test(start_paused = true)]
async fn only_changes_of_outputs_are_saved() {
    let fixture = Fixture::new(None).await;
    assert_eq!(fixture.written_after(MOMENT).await, Some(vec![]));

    // Output 5 belongs to no light.
    fixture.report(&[], &[3, 5]);
    let changed = fixture.written_after(MOMENT).await;
    fixture.report(&[1], &[3, 5]);
    let unchanged = fixture.written_after(MAX_AGE * 10).await;

    assert_eq!(changed, Some(vec![3, 5]));
    assert_eq!(unchanged, None);
}

#[rstest]
#[case::on(Some(5), &[3], true)]
#[case::off(Some(5), &[5], false)]
#[case::never_returns(Some(0), &[3], false)]
#[tokio::test(start_paused = true)]
async fn file_stays_fresh_while_a_light_with_a_limit_is_on(
    #[case] max_outage_minutes: Option<u32>,
    #[case] outputs: &[usize],
    #[case] expected: bool,
) {
    let fixture = Fixture::new(max_outage_minutes).await;
    fixture.report(&[], outputs);
    assert!(fixture.written_after(MOMENT).await.is_some());

    let before = fixture.written_after(MAX_AGE * 9 / 10).await;
    let after = fixture.written_after(MAX_AGE / 10).await;
    let next = fixture.written_after(MAX_AGE).await;

    assert_eq!(before, None);
    assert_eq!(after.is_some(), expected);
    assert_eq!(next.is_some(), expected);
}

#[tokio::test(start_paused = true)]
async fn last_state_is_saved_at_the_end() {
    let mut fixture = Fixture::new(None).await;
    fixture.report(&[], &[3]);
    fixture.written_after(MOMENT).await;

    // The K-Bus loop ends.
    fixture.snapshot_tx = unbounded_channel().0;
    timeout(MOMENT, &mut fixture.saving).await.unwrap().unwrap();

    assert_eq!(fixture.take_file(), Some(vec![3]));
}
