//! The chart and the recordings: what `feed` reads of the map is what `picture::placement` needs.

use picture::{Chart, Placement};

#[test]
fn the_sample_lies_on_the_chart_as_it_is() {
    let recording = feed::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/senaki.acmi").as_ref()).unwrap().recording;
    let chart = Chart { origin_latitude: 42.24, origin_longitude: 42.05, ..Chart::default() };
    assert!(Placement::of(&chart, &recording.anchors).unwrap().is_same_map());
    let elsewhere = Chart { origin_latitude: 35.0, origin_longitude: 36.0, ..Chart::default() };
    assert_eq!(Placement::of(&elsewhere, &recording.anchors), None);
}

/// Without `U|V`, the reader lays the positions on a plane of its own around the reference point of the file.
#[test]
fn a_recording_without_flat_coordinates_is_placed_too() {
    let mut text = String::from("FileType=text/acmi/tacview\nFileVersion=2.2\n0,ReferenceLongitude=41\n0,ReferenceLatitude=42\n#0\n");
    for step in 0..40 {
        // around Senaki, at 42.05 E and 42.24 N
        let (longitude, latitude) = (0.5 + (step % 8) as f64 * 0.1, 0.1 + (step / 8) as f64 * 0.1);
        text += &format!("{:x},T={longitude:.7}|{latitude:.7}|5000,Type=Air+FixedWing\n", step + 1);
    }
    text += "ff,T=1.05|0.24|0,Type=Navaid+Static+Bullseye,Color=Blue\n";
    let recording = feed::parse(text.as_bytes()).unwrap().recording;
    let chart = Chart { origin_latitude: 42.24, origin_longitude: 42.05, ..Chart::default() };
    let placement = Placement::of(&chart, &recording.anchors).unwrap();
    let (placed, there) = (placement.on_map([0.0, 0.0]), recording.bullseye(world::Side::Blue).unwrap());
    assert!((placed[0] - there[0]).hypot(placed[1] - there[1]) < 5.0, "{placed:?} instead of {there:?}");
}
