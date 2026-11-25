//! Shared business operations for the 12M appliance Endpoints.
#[cfg(test)]
use super::global::{BASE_DATA_A, BASE_DATA_B, BASE_FILE_A, BASE_FILE_B, Loan};
use super::global::{OVEN, STOVE};
use super::imp::Arguments;
use hibana::{Endpoint, g, runtime::program::Projectable};

pub(super) const RACK: u8 = 57;
pub(super) const SESSION: u32 = 121;

pub(super) type Grant<'r, const DEVICE: u8, const LABEL: u8> = g::Msg<LABEL, Endpoint<'r, DEVICE>>;
pub(super) type Work<const LABEL: u8, const OP: u8> = g::Msg<LABEL, Arguments<OP>>;
pub(super) type Reply<'r, const DEVICE: u8> = g::Msg<DEVICE, &'r [u8]>;
pub(super) type Returned<'r, const DEVICE: u8> = g::Msg<DEVICE, Endpoint<'r, DEVICE>>;

pub(super) type Submission<const OP: u8> = g::Msg<OP, Arguments<OP, true>>;
pub(super) type FileResult<'r, const OP: u8> = g::Msg<OP, &'r [u8]>;

#[cfg(test)]
pub(super) fn preparation<
    const FILE: u8,
    const CHEF: u8,
    const OP: u8,
    const O: u8,
    const S: u8,
>() -> impl Projectable + Copy {
    g::seq(
        g::send::<FILE, CHEF, Submission<OP>>(),
        paired_work::<CHEF, OP, O, S>(),
    )
}

#[cfg(test)]
pub(super) fn paired_work<const CHEF: u8, const OP: u8, const O: u8, const S: u8>()
-> impl Projectable + Copy {
    let grants = g::par(
        g::send::<RACK, CHEF, Grant<OVEN, O>>(),
        g::send::<RACK, CHEF, Grant<STOVE, S>>(),
    );
    let requests = g::par(
        g::send::<CHEF, OVEN, Work<O, OP>>(),
        g::send::<CHEF, STOVE, Work<S, OP>>(),
    );
    let replies = g::par(
        g::send::<OVEN, CHEF, Reply<OVEN>>(),
        g::send::<STOVE, CHEF, Reply<STOVE>>(),
    );
    g::seq(grants, g::seq(requests, replies))
}

pub(super) fn returns<const CHEF: u8>() -> impl Projectable + Copy {
    g::par(
        g::send::<CHEF, RACK, Returned<OVEN>>(),
        g::send::<CHEF, RACK, Returned<STOVE>>(),
    )
}

#[cfg(test)]
pub(super) fn joint<const FILE: u8, const CHEF: u8, const OP: u8, const O: u8, const S: u8>()
-> impl Projectable {
    g::seq(
        preparation::<FILE, CHEF, OP, O, S>(),
        g::par(g::send::<CHEF, FILE, FileResult<OP>>(), returns::<CHEF>()),
    )
}

#[cfg(test)]
pub(super) fn base_files() -> impl Projectable {
    g::par(
        g::send::<BASE_DATA_A, RACK, Loan<BASE_FILE_A>>(),
        g::send::<BASE_DATA_B, RACK, Loan<BASE_FILE_B>>(),
    )
}
