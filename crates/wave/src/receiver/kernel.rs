//! The signal itself: every pulse of the dwell for a tile of cells, then its processing. Written once, compiled for several sets of
//! instructions: no contraction, no function of the system, so that all give the same bits.

use super::dwell::MOST_PULSES_OF_FILTERS;
use super::filters::{Bank, Canceller, Filters, GROUND_LEVEL, Residue, before};
use super::map::Map;
use super::threshold::{GUARDS, LEFT_OUT, REFERENCES};
use super::{BEAM_FALL, Ground, PULSE_CELLS, Processing, Receiver, Return, SEA_SPREAD_MPS, WIND_SHARE};
use crate::chance::{bell, exp_f32, key, noise_row, turn_f32};

/// Cells of a tile before the first that can be tested.
pub(super) const MARGIN: usize = REFERENCES + GUARDS;
/// Those at both ends, and the last one, which lacks its neighbour.
pub(super) const UNTESTED: usize = 2 * MARGIN + 1;
/// Lanes of the comparison with the references.
const LANES: usize = 16;
/// Places on the ground that are added for each pulse, a few to a beam: beyond them the beam gives nothing back.
pub(super) const PLACES_SEEN: usize = 8;
pub(super) const PLACES_PER_BEAM: f64 = 2.5;
/// The places seen by one pulse: the first of them, and the amplitude each adds.
type Seen = (usize, [f32; PLACES_SEEN]);
const MOST_PULSES: usize = MOST_PULSES_OF_FILTERS + 2;

/// What each draw of chance is for.
#[repr(u64)]
enum Draw {
    Noise = 1,
    StillGround,
    WindyGround,
    Sea,
    SpeedOfSea,
    Instability,
}

type Lanes<const W: usize> = [f32; W];

#[derive(Clone, Copy)]
struct Complex<const W: usize> {
    re: Lanes<W>,
    im: Lanes<W>,
}

impl<const W: usize> Complex<W> {
    #[inline(always)]
    fn power(&self) -> Lanes<W> {
        std::array::from_fn(|lane| self.re[lane] * self.re[lane] + self.im[lane] * self.im[lane])
    }

    const ZERO: Complex<W> = Complex { re: [0.0; W], im: [0.0; W] };

    #[inline(always)]
    fn add_scaled(&mut self, scale: f32, other: &Complex<W>) {
        add_scaled(&mut self.re, scale, &other.re);
        add_scaled(&mut self.im, scale, &other.im);
    }

    /// By a small angle.
    #[inline(always)]
    fn turn(&mut self, angle: f32) {
        for lane in 0..W {
            let (re, im) = (self.re[lane], self.im[lane]);
            self.re[lane] = re - angle * im;
            self.im[lane] = im + angle * re;
        }
    }
}

/// Adds many rows at once, group of lanes by group of lanes, so that the sums stay in the registers.
#[inline(always)]
fn add_all<'a, const W: usize>(sum: &mut Lanes<W>, terms: impl Iterator<Item = (f32, &'a Lanes<W>)> + Clone) {
    for start in (0..W).step_by(LANES) {
        let group: &mut [f32; LANES] = (&mut sum[start..start + LANES]).try_into().unwrap();
        let mut total = *group;
        for (scale, row) in terms.clone() {
            let row: &[f32; LANES] = row[start..start + LANES].try_into().unwrap();
            for lane in 0..LANES {
                total[lane] += scale * row[lane];
            }
        }
        *group = total;
    }
}

#[inline(always)]
fn add_scaled<const W: usize>(sum: &mut Lanes<W>, scale: f32, other: &Lanes<W>) {
    for lane in 0..W {
        sum[lane] += scale * other[lane];
    }
}

/// One place on the ground, across the cells of the tile.
struct Place<const W: usize> {
    land_level: Lanes<W>,
    sea_level: Lanes<W>,
    still: Complex<W>,
    /// Still, and moved by the wind.
    land: Complex<W>,
    sea: Complex<W>,
    sea_hz: f64,
}

impl<const W: usize> Default for Place<W> {
    fn default() -> Self {
        let nothing = Complex::ZERO;
        Place { land_level: [0.0; W], sea_level: [0.0; W], still: nothing, land: nothing, sea: nothing, sea_hz: 0.0 }
    }
}

/// What is asked: rows and cells, and what lies there.
pub(super) struct Job<'a> {
    pub radar: u64,
    pub first_row: i64,
    pub rows: usize,
    pub returns: &'a [Return<'a>],
    /// Beams since the start of the first turn at which each return is met.
    pub met_beams: &'a [f64],
    pub ground: Option<Ground<'a>>,
    pub wants_raw: bool,
    /// Without the filter of what does not move, whose threshold follows the ground itself from cell to cell.
    pub leaves_still_out: bool,
    /// Ground up to so many cells from the first counts as seen, even past the end of the tile: some ground and none do not round alike, and
    /// the width of a tile must change nothing.
    pub reach: usize,
    pub memory: Memory,
}

/// What a tile does with the pulses as they are before any return is added to them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Memory {
    Forget,
    /// For whoever may ask for the same pulses again without the returns.
    Keep,
    /// Takes those that the last job kept, instead of making them again.
    Recall,
}

/// Pulses without any return, and what is known of the ground under them.
struct Kept<const W: usize> {
    /// In the order in which they are asked, each with what the instability of the transmitter turns it by.
    pulses: Vec<(Complex<W>, f32)>,
    /// Pulses already taken again.
    taken: usize,
    /// Of filters: by row, what is known, and what the filter of still echoes is held against.
    rows: Vec<(Known<W>, Lanes<W>)>,
}

/// Working memory for tiles of `W` cells, of which `W - UNTESTED` are tested.
pub(super) struct Tile<const W: usize> {
    places: Vec<Place<W>>,
    first_place: i64,
    has_land: bool,
    has_sea: bool,
    /// In the tile or past its end.
    has_ground: bool,
    /// Returns in the tile: which, first cell, amplitude in the three cells from there.
    echoes: Vec<(usize, usize, [f32; 3])>,
    strengths: Vec<Lanes<W>>,
    floors: Vec<Lanes<W>>,
    kept: Kept<W>,
}

impl<const W: usize> Default for Tile<W> {
    fn default() -> Self {
        Tile {
            places: Vec::new(),
            first_place: 0,
            has_land: false,
            has_sea: false,
            has_ground: false,
            echoes: Vec::new(),
            strengths: Vec::new(),
            floors: Vec::new(),
            kept: Kept { pulses: Vec::new(), taken: 0, rows: Vec::new() },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Instructions {
    Any,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "x86_64")]
    Avx512,
}

impl Instructions {
    pub fn best() -> Instructions {
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512vl") && is_x86_feature_detected!("avx512dq") {
                return Instructions::Avx512;
            }
            if is_x86_feature_detected!("avx2") {
                return Instructions::Avx2;
            }
        }
        Instructions::Any
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn play_avx2<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map) {
    play_body(receiver, job, first_cell, tile, map);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512vl,avx512dq")]
fn play_avx512<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map) {
    play_body(receiver, job, first_cell, tile, map);
}

/// Plays the pulses for `W` cells from `first_cell` on, and writes what comes out of the cells that can be tested.
pub(super) fn play<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map) {
    match receiver.instructions {
        // SAFETY: `Instructions::best` found these instructions on this processor
        #[cfg(target_arch = "x86_64")]
        Instructions::Avx2 => unsafe { play_avx2(receiver, job, first_cell, tile, map) },
        #[cfg(target_arch = "x86_64")]
        Instructions::Avx512 => unsafe { play_avx512(receiver, job, first_cell, tile, map) },
        Instructions::Any => play_body(receiver, job, first_cell, tile, map),
    }
}

#[inline(always)]
fn play_body<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map) {
    if job.memory == Memory::Recall {
        tile.echoes.clear();
        tile.kept.taken = 0;
    } else {
        tile.prepare(receiver, job, first_cell);
        tile.kept.pulses.clear();
        tile.kept.rows.clear();
    }
    match &receiver.processing {
        Processing::Filters(filters) => filter(receiver, job, first_cell, tile, map, filters),
        Processing::Canceller(canceller) => cancel(receiver, job, first_cell, tile, map, canceller),
    }
}

impl<const W: usize> Tile<W> {
    #[inline(always)]
    pub fn prepare(&mut self, receiver: &Receiver, job: &Job, first_cell: i64) {
        self.echoes.clear();
        for (index, one) in job.returns.iter().enumerate() {
            let cell = one.range_m / receiver.cell_m - first_cell as f64;
            let first = (cell - PULSE_CELLS).ceil().max(0.0);
            if cell + PULSE_CELLS <= 0.0 || first >= W as f64 {
                continue;
            }
            let part = |offset: usize| ((1.0 - (first + offset as f64 - cell).abs() / PULSE_CELLS).max(0.0) * one.amplitude) as f32;
            self.echoes.push((index, first as usize, std::array::from_fn(part)));
        }
        (self.has_land, self.has_sea, self.has_ground) = (false, false, false);
        let Some(ground) = job.ground else { return };
        let (first, last) = (job.first_row - 2, job.first_row + job.rows as i64);
        self.first_place = receiver.first_place(receiver.dwell.pulse_beams(first, 0));
        let count = (receiver.first_place(receiver.dwell.pulse_beams(last, 0)) - self.first_place) as usize + PLACES_SEEN;
        let read = self.places_read(receiver, job);
        self.places.resize_with(count, Place::default);
        for (index, result) in self.places.iter_mut().enumerate() {
            let place = self.first_place + index as i64;
            (result.land_level, result.sea_level) = ([0.0; W], [0.0; W]);
            ground(receiver.bearing_of_place(place), first_cell, &mut result.land_level, &mut result.sea_level);
            // all of them, without a way out: the lanes go together
            let is_any = |levels: &Lanes<W>| levels.iter().fold(false, |is_any, level| is_any | (*level > 0.0));
            let (is_land, is_sea) = (is_any(&result.land_level), is_any(&result.sea_level));
            (self.has_land, self.has_sea) = (self.has_land || is_land, self.has_sea || is_sea);
            let cell = first_cell as u32;
            let is_read = read.contains(&place);
            if is_land && is_read {
                // the same ground at each turn, unless the radar moves
                let there = if receiver.is_airborne { [place as u64, 1] } else { [place.rem_euclid(receiver.places_per_turn) as u64, 0] };
                let mut windy = Complex::<W>::ZERO;
                noise_row(
                    key(&[job.radar, Draw::StillGround as u64, there[0], there[1]]),
                    cell,
                    &mut result.still.re,
                    &mut result.still.im,
                );
                noise_row(key(&[job.radar, Draw::WindyGround as u64, place as u64]), cell, &mut windy.re, &mut windy.im);
                let (still_share, windy_share) = (1.0 - WIND_SHARE as f32, WIND_SHARE as f32);
                for lane in 0..W {
                    let (still, moved) = ((result.land_level[lane] * still_share).sqrt(), (result.land_level[lane] * windy_share).sqrt());
                    result.still.re[lane] *= still;
                    result.still.im[lane] *= still;
                    result.land.re[lane] = result.still.re[lane] + moved * windy.re[lane];
                    result.land.im[lane] = result.still.im[lane] + moved * windy.im[lane];
                }
            } else {
                (result.still, result.land) = (Complex::ZERO, Complex::ZERO);
            }
            if is_sea && is_read {
                noise_row(key(&[job.radar, Draw::Sea as u64, place as u64]), cell, &mut result.sea.re, &mut result.sea.im);
                for lane in 0..W {
                    let level = result.sea_level[lane].sqrt();
                    result.sea.re[lane] *= level;
                    result.sea.im[lane] *= level;
                }
                result.sea_hz =
                    2.0 * SEA_SPREAD_MPS * bell(key(&[job.radar, Draw::SpeedOfSea as u64, place as u64]))[0] / receiver.wavelength_m;
            } else {
                result.sea = Complex::ZERO;
            }
        }
        self.has_ground = self.has_land || self.has_sea;
        let mut place = self.first_place;
        while !self.has_ground && job.reach > W && place < self.first_place + count as i64 {
            let (mut land, mut sea) = ([0f32; WIDEST], [0f32; WIDEST]);
            ground(receiver.bearing_of_place(place), first_cell + W as i64, &mut land[..job.reach - W], &mut sea[..job.reach - W]);
            self.has_ground = land.iter().chain(&sea).fold(false, |is_any, level| is_any | (*level > 0.0));
            place += 1;
        }
    }

    /// The places that the pulses to play look at; the canceller begins before the first row.
    fn places_read(&self, receiver: &Receiver, job: &Job) -> std::ops::Range<i64> {
        let dwell = &receiver.dwell;
        let first_row = if dwell.delays > 0 { job.first_row - 2 } else { job.first_row };
        let last_row = job.first_row + job.rows as i64 - 1;
        let last_pulse = dwell.row(last_row).pulses - 1;
        receiver.first_place(dwell.pulse_beams(first_row, 0))..receiver.first_place(dwell.pulse_beams(last_row, last_pulse)) + PLACES_SEEN as i64
    }

    #[inline(always)]
    fn seen(&self, receiver: &Receiver, beams: f64) -> Seen {
        let first = receiver.first_place(beams);
        let offset = (beams - first as f64 * receiver.place_beams) as f32;
        let (step, fall, scale) = (receiver.place_beams as f32, -BEAM_FALL as f32, receiver.place_scale);
        let mut weights = [0f32; PLACES_SEEN];
        for (index, weight) in weights.iter_mut().enumerate() {
            let away = offset - index as f32 * step;
            *weight = scale * exp_f32(fall * away * away);
        }
        ((first - self.first_place) as usize, weights)
    }

    /// The ground's mean strength in one pulse, land and sea, once the neighbour cells are mixed.
    #[inline(always)]
    fn levels(&self, receiver: &Receiver, beams: f64) -> (Lanes<W>, Lanes<W>) {
        let (mut land, mut sea) = ([0f32; W], [0f32; W]);
        if self.has_land || self.has_sea {
            let (first, weights) = self.seen(receiver, beams);
            let places = &self.places[first..first + PLACES_SEEN];
            if self.has_land {
                add_all(&mut land, places.iter().zip(&weights).map(|(place, weight)| (weight * weight, &place.land_level)));
            }
            if self.has_sea {
                add_all(&mut sea, places.iter().zip(&weights).map(|(place, weight)| (weight * weight, &place.sea_level)));
            }
            for level in [&mut land, &mut sea] {
                for lane in 0..W - 1 {
                    level[lane] = OWN * OWN * level[lane] + NEXT * NEXT * level[lane + 1];
                }
            }
        }
        (land, sea)
    }

    /// Pulses of one row, as complex samples; gives back which places each has seen.
    #[inline(always)]
    fn pulses(
        &mut self,
        receiver: &Receiver,
        job: &Job,
        first_cell: i64,
        row: i64,
        pulses: std::ops::Range<usize>,
        samples: &mut [Complex<W>],
    ) -> [Seen; MOST_PULSES] {
        let mut seen = [(0, [0f32; PLACES_SEEN]); MOST_PULSES];
        if job.memory == Memory::Recall {
            for sample in samples.iter_mut() {
                let (clean, turn) = &self.kept.pulses[self.kept.taken];
                *sample = *clean;
                sample.turn(*turn);
                self.kept.taken += 1;
            }
            return seen;
        }
        let dwell = &receiver.dwell;
        let shape = dwell.row(row);
        let noise = key(&[job.radar, Draw::Noise as u64, row as u64]);
        // by whole groups of lanes, and no more of them than there are pulses
        let (mut instability, mut unused) = ([0f32; MOST_PULSES.next_multiple_of(8)], [0f32; 8]);
        let of_row = key(&[job.radar, Draw::Instability as u64, row as u64]);
        for (group, instability) in instability[..pulses.end.next_multiple_of(8)].as_chunks_mut::<8>().0.iter_mut().enumerate() {
            noise_row(of_row, 8 * group as u32, instability, &mut unused);
        }
        for (sample, pulse) in samples.iter_mut().zip(pulses.clone()) {
            let beams = dwell.pulse_beams(row, pulse);
            let mut sum = Complex::<W>::ZERO;
            noise_row(key(&[noise, pulse as u64]), first_cell as u32, &mut sum.re, &mut sum.im);
            if self.has_land || self.has_sea {
                let (first, weights) = self.seen(receiver, beams);
                seen[pulse] = (first, weights);
                let places = &self.places[first..first + PLACES_SEEN];
                if self.has_land {
                    add_all(&mut sum.re, places.iter().zip(&weights).map(|(place, weight)| (*weight, &place.land.re)));
                    add_all(&mut sum.im, places.iter().zip(&weights).map(|(place, weight)| (*weight, &place.land.im)));
                }
                if self.has_sea {
                    for (place, &weight) in places.iter().zip(&weights) {
                        let (cosine, sine) = turn_f32(place.sea_hz * beams * dwell.beam_s);
                        let (cosine, sine) = (weight * cosine, weight * sine);
                        for lane in 0..W {
                            sum.re[lane] += cosine * place.sea.re[lane] - sine * place.sea.im[lane];
                            sum.im[lane] += cosine * place.sea.im[lane] + sine * place.sea.re[lane];
                        }
                    }
                }
            }
            // a pulse is a little longer than a cell: neighbours share part of their noise and of their ground
            for part in [&mut sum.re, &mut sum.im] {
                for lane in 0..W - 1 {
                    part[lane] = OWN * part[lane] + NEXT * part[lane + 1];
                }
            }
            *sample = sum;
        }
        let turn = |pulse: usize| std::f32::consts::SQRT_2 * instability[pulse] * receiver.instability;
        if job.memory == Memory::Keep {
            self.kept.pulses.extend(samples.iter().zip(pulses.clone()).map(|(sample, pulse)| (*sample, turn(pulse))));
        }
        for &(index, first, parts) in &self.echoes {
            let one = &job.returns[index];
            let doppler_hz = dwell.played_hz(shape, -2.0 * one.radial_speed_mps / receiver.wavelength_m);
            for (sample, pulse) in samples.iter_mut().zip(pulses.clone()) {
                let away = dwell.pulse_beams(row, pulse) - job.met_beams[index];
                // too far to change anything
                if away.abs() > 5.0 {
                    continue;
                }
                let time_s = away * dwell.beam_s;
                let beam = exp_f32((-BEAM_FALL * away * away) as f32);
                let (cosine, sine) = turn_f32(one.phase_turns + doppler_hz * time_s);
                let (mut re, mut im) = (beam * cosine, beam * sine);
                if let Some(modulation) = one.modulation {
                    let [by_re, by_im] = modulation(time_s);
                    (re, im) = (re * by_re - im * by_im, re * by_im + im * by_re);
                }
                for (lane, part) in (first..W).zip(parts) {
                    sample.re[lane] += re * part;
                    sample.im[lane] += im * part;
                }
            }
        }
        for (sample, pulse) in samples.iter_mut().zip(pulses) {
            sample.turn(turn(pulse));
        }
        seen
    }
}

/// Weights of a cell and of the next one: pulses of `PULSE_CELLS` cells share 23 % of their noise.
const OWN: f32 = 0.970_4;
const NEXT: f32 = 0.241_4;

/// For the group of cells from `start` on, the sum of the references around each, without the greatest ones. `wide` goes on with zeros past
/// the last cell.
#[inline(always)]
fn references(wide: &[f32; WIDEST], start: usize) -> [f32; LANES] {
    let mut greatest = [[0f32; LANES]; LEFT_OUT];
    let mut sum = [0f32; LANES];
    let mut add = |from: usize| {
        let values: &[f32; LANES] = wide[from..from + LANES].try_into().unwrap();
        for lane in 0..LANES {
            let value = values[lane];
            sum[lane] += value;
            let (first, second, third) = (greatest[0][lane], greatest[1][lane], greatest[2][lane]);
            greatest[0][lane] = larger(value, first);
            let value = smaller(value, first);
            greatest[1][lane] = larger(value, second);
            let value = smaller(value, second);
            greatest[2][lane] = larger(value, third);
        }
    };
    for reference in 0..REFERENCES {
        add(start - MARGIN + reference);
    }
    for reference in 0..REFERENCES {
        add(start + GUARDS + 1 + reference);
    }
    std::array::from_fn(|lane| sum[lane] - (greatest[0][lane] + greatest[1][lane] + greatest[2][lane]))
}

/// Room for whole groups of lanes past the last cell.
const WIDEST: usize = 160;

/// First cells of the groups of lanes that hold those to test.
#[inline(always)]
fn groups(width: usize) -> impl Iterator<Item = usize> {
    (MARGIN..width - MARGIN - 1).step_by(LANES)
}

#[inline(always)]
fn larger(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline(always)]
fn smaller(a: f32, b: f32) -> f32 {
    if a > b { b } else { a }
}

/// Best of the filters in each cell.
struct Best<const W: usize> {
    ratio: Lanes<W>,
    alone: Lanes<W>,
    /// Over what is there without any echo, and that.
    power: Lanes<W>,
    level: Lanes<W>,
    filter: [u32; W],
}

#[inline(always)]
fn filter<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map, all: &[Filters]) {
    let mut samples = [Complex::<W>::ZERO; MOST_PULSES];
    let mut powers = [[0f32; W]; MOST_PULSES_OF_FILTERS];
    for index in 0..job.rows {
        let row = job.first_row + index as i64;
        let filters = &all[receiver.dwell.rate_of(row)];
        let count = receiver.dwell.row(row).pulses;
        let seen = tile.pulses(receiver, job, first_cell, row, 0..count, &mut samples[..count]);
        let samples = &samples[..count];
        let (known, still_map) = if job.memory == Memory::Recall {
            tile.kept.rows[index]
        } else {
            let known = tile.known(receiver, receiver.dwell.centre_beams(row));
            let mut still_map = [1f32; W];
            if known.is_any {
                // the filter of what does not move is the same in both banks
                let (weights, residue) = (&filters.in_clear.half[0].re, filters.in_clear.residues[0]);
                let still = tile.still(seen[..count].iter().copied().zip(weights.iter().copied())).power();
                for lane in 0..W {
                    still_map[lane] += still[lane] + residue.land * WIND_SHARE as f32 * known.land[lane] + residue.sea * known.sea[lane];
                }
            }
            if job.memory == Memory::Keep {
                tile.kept.rows.push((known, still_map));
            }
            (known, still_map)
        };
        let is_ground: [bool; W] = std::array::from_fn(|lane| known.land[lane] + known.sea[lane] > GROUND_LEVEL);
        let tested = &is_ground[MARGIN..W - MARGIN - 1];
        let mut best = Best { ratio: [0.0; W], alone: [0.0; W], power: [0.0; W], level: [1.0; W], filter: [0; W] };
        if tested.iter().any(|is_ground| !is_ground) {
            pass::<W>(&filters.in_clear, filters, samples, &still_map, &known, &mut best, map, index, first_cell, None, &mut powers, job.leaves_still_out);
        }
        if tested.iter().any(|is_ground| *is_ground) {
            pass::<W>(
                &filters.on_ground,
                filters,
                samples,
                &still_map,
                &known,
                &mut best,
                map,
                index,
                first_cell,
                Some(&is_ground),
                &mut powers,
                job.leaves_still_out,
            );
        }
        map.write(index, first_cell, W, |cells, lanes| {
            cells.score[..].copy_from_slice(&best.ratio[lanes.clone()]);
            cells.alone.copy_from_slice(&best.alone[lanes.clone()]);
            cells.power.copy_from_slice(&best.power[lanes.clone()]);
            cells.level.copy_from_slice(&best.level[lanes.clone()]);
            for (to, from) in cells.filter.iter_mut().zip(&best.filter[lanes.clone()]) {
                *to = *from as u8;
            }
        });
        if job.wants_raw {
            write_raw(samples, map, index, first_cell);
        }
    }
}

impl<const W: usize> Tile<W> {
    /// The ground that does not move, as pulses with these weights add it up: the radar has learnt it from the turns before.
    #[inline(always)]
    fn still(&self, pulses: impl Iterator<Item = (Seen, f32)> + Clone) -> Complex<W> {
        let mut by_place = [0f32; PLACES_SEEN + 6];
        let first = pulses.clone().map(|((from, _), _)| from).min().unwrap_or_default();
        for ((from, seen), weight) in pulses {
            for (sum, seen) in by_place[from - first..].iter_mut().zip(&seen) {
                *sum += weight * seen;
            }
        }
        let mut still = Complex::<W>::ZERO;
        // the last places are seen by no pulse
        let count = by_place.iter().rposition(|weight| *weight != 0.0).map_or(0, |last| last + 1);
        let places = &self.places[first..];
        add_all(&mut still.re, places.iter().zip(&by_place[..count]).map(|(place, weight)| (*weight, &place.still.re)));
        add_all(&mut still.im, places.iter().zip(&by_place[..count]).map(|(place, weight)| (*weight, &place.still.im)));
        for part in [&mut still.re, &mut still.im] {
            for lane in 0..W - 1 {
                part[lane] = OWN * part[lane] + NEXT * part[lane + 1];
            }
        }
        still
    }

    /// What the ground gives where the row looks.
    #[inline(always)]
    fn known(&self, receiver: &Receiver, beams: f64) -> Known<W> {
        let (land, sea) = self.levels(receiver, beams);
        let still = if self.has_land { self.still(std::iter::once((self.seen(receiver, beams), 1.0))).power() } else { [0.0; W] };
        let moving: Lanes<W> = std::array::from_fn(|lane| WIND_SHARE as f32 * land[lane] + sea[lane]);
        Known { is_any: self.has_ground, land, sea, steady: std::array::from_fn(|lane| still[lane] + moving[lane]) }
    }
}

/// What a radar knows of the ground in each cell, from the turns before: strength of one pulse.
#[derive(Clone, Copy)]
struct Known<const W: usize> {
    is_any: bool,
    /// Means over all the ground alike.
    land: Lanes<W>,
    sea: Lanes<W>,
    /// Of that very ground.
    steady: Lanes<W>,
}

impl<const W: usize> Known<W> {
    /// What it leaves after a filter.
    #[inline(always)]
    fn left(&self, residue: &Residue, lane: usize) -> f32 {
        residue.land * self.land[lane] + residue.sea * self.sea[lane] + residue.instability * self.steady[lane]
    }
}

/// One bank over the tile; keeps the best where `only` allows.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn pass<const W: usize>(
    bank: &Bank,
    filters: &Filters,
    samples: &[Complex<W>],
    still_map: &Lanes<W>,
    known: &Known<W>,
    best: &mut Best<W>,
    map: &mut Map,
    index: usize,
    first_cell: i64,
    only: Option<&[bool; W]>,
    powers: &mut [Lanes<W>; MOST_PULSES_OF_FILTERS],
    leaves_still_out: bool,
) {
    let count = samples.len();
    for (filter, weights) in bank.half.iter().enumerate() {
        let has_mirror = filter > 0 && 2 * filter < count;
        for start in (0..W).step_by(LANES) {
            // group of lanes by group of lanes, so that the sums stay in the registers
            let (mut re_by_re, mut im_by_re, mut re_by_im, mut im_by_im) = ([0f32; LANES], [0f32; LANES], [0f32; LANES], [0f32; LANES]);
            for (pulse, sample) in samples.iter().enumerate().take(MOST_PULSES_OF_FILTERS) {
                let (by_re, by_im) = (weights.re[pulse], weights.im[pulse]);
                let re: &[f32; LANES] = sample.re[start..start + LANES].try_into().unwrap();
                let im: &[f32; LANES] = sample.im[start..start + LANES].try_into().unwrap();
                for lane in 0..LANES {
                    re_by_re[lane] += by_re * re[lane];
                    im_by_re[lane] += by_re * im[lane];
                    re_by_im[lane] += by_im * re[lane];
                    im_by_im[lane] += by_im * im[lane];
                }
            }
            for lane in 0..LANES {
                let (re, im) = (re_by_re[lane] + im_by_im[lane], im_by_re[lane] - re_by_im[lane]);
                powers[filter][start + lane] = re * re + im * im;
            }
            if has_mirror {
                for lane in 0..LANES {
                    let (re, im) = (re_by_re[lane] - im_by_im[lane], im_by_re[lane] + re_by_im[lane]);
                    powers[count - filter][start + lane] = re * re + im * im;
                }
            }
        }
    }
    let (multiplier, known_reference) = (filters.threshold.multiplier as f32, filters.threshold.known_reference as f32);
    let allowed: [bool; W] = std::array::from_fn(|lane| only.is_none_or(|only| only[lane]));
    for lane in MARGIN..W - MARGIN - 1 {
        if allowed[lane] && !leaves_still_out {
            let ratio = powers[0][lane] / (filters.still_threshold * still_map[lane]);
            (best.ratio[lane], best.alone[lane]) = (ratio, ratio / filters.still_alone);
            (best.power[lane], best.level[lane], best.filter[lane]) = (powers[0][lane] / still_map[lane], still_map[lane], 0);
        }
    }
    let by_alone = 1.0 / filters.alone;
    for filter in 1..count {
        let mut wide = [0f32; WIDEST];
        wide[..W].copy_from_slice(&powers[filter]);
        let residue = bank.residues[filter];
        for start in groups(W) {
            let mut level = references(&wide, start);
            let mut floor = [1f32; LANES];
            if known.is_any {
                for lane in 0..LANES {
                    let left = known.left(&residue, start + lane);
                    floor[lane] = 1.0 + left;
                    level[lane] = larger(level[lane], if left > 0.1 { known_reference * floor[lane] } else { 0.0 });
                }
            }
            let ratios: &mut [f32; LANES] = (&mut best.ratio[start..start + LANES]).try_into().unwrap();
            let alones: &mut [f32; LANES] = (&mut best.alone[start..start + LANES]).try_into().unwrap();
            let strongest: &mut [f32; LANES] = (&mut best.power[start..start + LANES]).try_into().unwrap();
            let levels: &mut [f32; LANES] = (&mut best.level[start..start + LANES]).try_into().unwrap();
            let chosen: &mut [u32; LANES] = (&mut best.filter[start..start + LANES]).try_into().unwrap();
            let allowed: &[bool; LANES] = allowed[start..start + LANES].try_into().unwrap();
            for lane in 0..LANES {
                let power = wide[start + lane];
                let ratio = power / (multiplier * level[lane]);
                let ratio = if allowed[lane] { ratio } else { 0.0 };
                let is_better = ratio > ratios[lane];
                ratios[lane] = if is_better { ratio } else { ratios[lane] };
                strongest[lane] = if is_better { power / floor[lane] } else { strongest[lane] };
                levels[lane] = if is_better { floor[lane] } else { levels[lane] };
                chosen[lane] = if is_better { filter as u32 } else { chosen[lane] };
                alones[lane] = larger(ratio * by_alone, alones[lane]);
            }
        }
    }
    map.write_filters(index, first_cell, W, count, only.map(|only| &only[..]), |filter| &powers[filter][..]);
}

#[inline(always)]
fn cancel<const W: usize>(receiver: &Receiver, job: &Job, first_cell: i64, tile: &mut Tile<W>, map: &mut Map, canceller: &Canceller) {
    let dwell = &receiver.dwell;
    let delays = dwell.delays;
    let mut samples = [Complex::<W>::ZERO; MOST_PULSES];
    tile.strengths.clear();
    let recalls = job.memory == Memory::Recall;
    if !recalls {
        tile.floors.clear();
    }
    if !dwell.is_in_bursts {
        // the pulses just before the first row
        let mut from = (job.first_row, 0);
        for index in (0..delays).rev() {
            from = before(dwell, from.0, from.1);
            tile.pulses(receiver, job, first_cell, from.0, from.1..from.1 + 1, &mut samples[index..index + 1]);
        }
    }
    let outputs = dwell.outputs(&dwell.pattern[0]);
    for index in 0..job.rows {
        let row = job.first_row + index as i64;
        let count = dwell.row(row).pulses;
        let new = if dwell.is_in_bursts { 0 } else { delays };
        tile.pulses(receiver, job, first_cell, row, 0..count, &mut samples[new..new + count]);
        let mut strength = [0f32; W];
        for output in delays..new + count {
            let mut sum = Complex::<W>::ZERO;
            for (back, &weight) in canceller.weights.iter().enumerate() {
                sum.add_scaled(weight, &samples[output - back]);
            }
            for lane in 0..W {
                strength[lane] += sum.re[lane] * sum.re[lane] + sum.im[lane] * sum.im[lane];
            }
        }
        for value in &mut strength {
            *value /= outputs as f32;
        }
        if job.wants_raw {
            write_raw(&samples[new..new + count], map, index, first_cell);
        }
        if !dwell.is_in_bursts {
            for back in 0..delays {
                samples[back] = samples[count + back];
            }
        }
        let mut floor = [1f32; W];
        if recalls {
            floor = tile.floors[index];
        } else if tile.has_ground {
            let known = tile.known(receiver, dwell.centre_beams(row));
            // what the moving beam leaves of the still ground is always the same, and learnt too
            let swept = tile
                .still(
                    canceller
                        .middle_output(dwell, row)
                        .into_iter()
                        .take(delays + 1)
                        .map(|(beams, weight)| (tile.seen(receiver, beams), weight)),
                )
                .power();
            let residue = Residue { land: canceller.residue.land * WIND_SHARE as f32, ..canceller.residue };
            for lane in 0..W {
                floor[lane] += swept[lane] + known.left(&residue, lane);
            }
        }
        map.write(index, first_cell, W, |cells, lanes| {
            for ((power, strength), floor) in cells.power.iter_mut().zip(&strength[lanes.clone()]).zip(&floor[lanes.clone()]) {
                *power = strength / floor;
            }
            cells.level.copy_from_slice(&floor[lanes]);
        });
        if !recalls {
            tile.floors.push(floor);
        }
        tile.strengths.push(strength);
    }
    let (multiplier, known_reference) = (canceller.threshold.multiplier as f32, canceller.threshold.known_reference as f32);
    let added = canceller.rows;
    for first in 0..(job.rows + 1).saturating_sub(added) {
        // added anew at each step: a sum that slides would depend on where it began
        let (mut sum, mut floor) = ([0f32; W], [0f32; W]);
        for row in first..first + added {
            add_scaled(&mut sum, 1.0 / added as f32, &tile.strengths[row]);
            add_scaled(&mut floor, 1.0 / added as f32, &tile.floors[row]);
        }
        let mut wide = [0f32; WIDEST];
        wide[..W].copy_from_slice(&sum);
        let mut ratio = [0f32; W];
        for start in groups(W) {
            let level = references(&wide, start);
            for lane in 0..LANES {
                let floor = floor[start + lane];
                let level = larger(level[lane], if floor > 1.1 { known_reference * floor } else { 0.0 });
                ratio[start + lane] = sum[start + lane] / (multiplier * level);
            }
        }
        map.write(first + (added - 1) / 2, first_cell, W, |cells, lanes| {
            cells.score.copy_from_slice(&ratio[lanes.clone()]);
            cells.alone.copy_from_slice(&ratio[lanes]);
        });
    }
}

/// Mean strength of the pulses before any processing.
#[inline(always)]
fn write_raw<const W: usize>(samples: &[Complex<W>], map: &mut Map, index: usize, first_cell: i64) {
    let mut sum = [0f32; W];
    for sample in samples {
        for lane in 0..W {
            sum[lane] += sample.re[lane] * sample.re[lane] + sample.im[lane] * sample.im[lane];
        }
    }
    map.write_raw(index, first_cell, W, |lanes, raw| {
        for (to, from) in raw.iter_mut().zip(&sum[lanes]) {
            *to = from / samples.len() as f32;
        }
    });
}

/// The pulses around one direction, before any processing, and what the ground gives there.
pub(super) struct Samples {
    /// Seconds since the antenna passed north at the first turn.
    pub times_s: Vec<f64>,
    /// Pulse after pulse: real and imaginary parts, cell by cell.
    pub pulses: Vec<[[f32; SAMPLED]; 2]>,
    pub land: [f32; SAMPLED],
    pub sea: [f32; SAMPLED],
}

/// Cells of `samples`, of which the last lacks its neighbour.
pub(super) const SAMPLED: usize = 32;

pub(super) fn samples(receiver: &Receiver, job: &Job, first_cell: i64) -> Samples {
    let dwell = &receiver.dwell;
    let mut tile = Tile::<SAMPLED>::default();
    tile.prepare(receiver, job, first_cell);
    let (land, sea) = tile.levels(receiver, dwell.centre_beams(job.first_row + job.rows as i64 / 2));
    let mut found = Samples { times_s: Vec::new(), pulses: Vec::new(), land, sea };
    let mut samples = [Complex::<SAMPLED>::ZERO; MOST_PULSES];
    for row in job.first_row..job.first_row + job.rows as i64 {
        let count = dwell.row(row).pulses;
        tile.pulses(receiver, job, first_cell, row, 0..count, &mut samples[..count]);
        for (pulse, sample) in samples[..count].iter().enumerate() {
            found.times_s.push(dwell.pulse_beams(row, pulse) * dwell.beam_s);
            found.pulses.push([sample.re, sample.im]);
        }
    }
    found
}
