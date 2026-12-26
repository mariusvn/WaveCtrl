//! What a plot says of its own errors, against the aircraft it comes from: the tracker believes it.

use picture::chart::AirfieldRadar;
use picture::geometry::{bearing_deg, distance_m};
use radar::{Answer, Detector, Findings, Look, Neighbourhood, OurModel, Plot, RadarModel, Replay, Sweep, stations};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use world::{Flat, Side, Terrain, World};

/// Our model, and how far across the ray each plot is from its aircraft, by radar, in the errors that it announces.
struct Watched(Arc<Mutex<BTreeMap<&'static str, Vec<f64>>>>);

impl Detector for Watched {
    fn examine(&self, look: &Look) -> Answer {
        OurModel.examine(look)
    }

    fn neighbourhood(&self, model: &RadarModel) -> Neighbourhood {
        OurModel.neighbourhood(model)
    }

    fn observe(&self, looks: &[Look], findings: &mut Findings) {
        OurModel.observe(looks, findings);
        // several together are one echo in the middle of them
        let [look] = looks else { return };
        for plot in findings.plots.iter().filter(|plot| plot.has_echo) {
            let (antenna, aircraft) = (look.antenna.position, look.state.position);
            let aside_deg = (bearing_deg([0.0, 0.0], plot.outwards) - bearing_deg(antenna, aircraft) + 540.0).rem_euclid(360.0) - 180.0;
            let across_m = aside_deg.to_radians() * distance_m(antenna, aircraft);
            self.0.lock().unwrap().entry(look.model.shown_as()).or_default().push((across_m / plot.error_across_m).abs());
        }
    }

    fn false_plots(&self, sweep: &Sweep, plots: &mut Vec<Plot>) {
        OurModel.false_plots(sweep, plots)
    }

    fn false_plots_per_m2(&self, sweep: &Sweep, slant_range_m: f64, outwards: Flat) -> f64 {
        OurModel.false_plots_per_m2(sweep, slant_range_m, outwards)
    }
}

/// Over ground that covers a part of the beam, or at a speed that one of its rates hardly sees, the middle of an echo is easily misplaced.
#[test]
fn bearings_err_by_what_the_plots_say() {
    let recording = feed::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi").as_ref()).unwrap().recording;
    let terrain = Terrain::parse(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.terrain")).unwrap()).unwrap();
    let stations = stations(&recording, &[AirfieldRadar { name: "Senaki".into(), position: [0.0, 0.0], mast_m: 25.0 }], Side::Blue);
    let errors = Arc::new(Mutex::new(BTreeMap::new()));
    let world = Arc::new(World { recording, terrain, stations, airports: Vec::new() });
    Replay::with_detector(world, Side::Blue, Box::new(Watched(errors.clone()))).picture_at(900.0);
    let errors = errors.lock().unwrap();
    assert_eq!(errors.len(), 3);
    for (radar, errors) in errors.iter() {
        let count = errors.len() as f64;
        let mean_square = errors.iter().map(|error| error * error).sum::<f64>() / count;
        let far = errors.iter().filter(|error| **error > 3.0).count() as f64 / count;
        assert!(count > 200.0 && mean_square.sqrt() < 1.3 && far < 0.03, "{radar}: {count} plots, {:.2}, {:.1} % beyond three", mean_square.sqrt(), 100.0 * far);
    }
}
