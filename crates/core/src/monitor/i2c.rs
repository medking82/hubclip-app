//! DDC/CI input select and capabilities over an I2C device.

use super::{DDC_ADDRESS, Ddc, INPUT, MAX_CAPABILITIES, system::Error};
use anyhow::{Context, Result};
use ddc::{Ddc as _, DdcCommand, commands::CapabilitiesRequest};
use ddc_i2c::I2cDdc;
use i2c::{Address, Master, ReadWrite};
use std::io;

pub(super) struct Connection<I>(I2cDdc<Guarded<I>>);

impl<I> Connection<I> {
    pub(super) fn new(device: I) -> Self {
        Self(I2cDdc::new(Guarded(device)))
    }
}

impl<I: Address<Error = io::Error> + ReadWrite> Ddc for Connection<I> {
    fn read_input(&mut self) -> Result<u16> {
        match self.0.get_vcp_feature(INPUT) {
            Ok(value) => Ok(value.value()),
            // ddc reports a valid unsupported-feature reply as a string error.
            Err(error)
                if matches!(&error, ddc_i2c::Error::Ddc(ddc::ErrorCode::Invalid(message))
                    if message == "Unsupported VCP code") =>
            {
                Err(error.into())
            }
            Err(error) => Err(anyhow::Error::new(error).context(Error::NoAnswer)),
        }
    }

    fn write_input(&mut self, input: u8) -> Result<()> {
        self.0
            .set_vcp_feature(INPUT, u16::from(input))
            .context(Error::NoAnswer)
    }

    fn capabilities(&mut self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        loop {
            // The size limit keeps the request offset within u16.
            let offset = bytes.len() as u16;
            let reply = self
                .0
                .execute(CapabilitiesRequest::new(offset))
                .context(Error::NoAnswer)?;
            if reply.offset != offset {
                return Err(anyhow::anyhow!("unexpected capabilities reply offset")
                    .context(Error::NoAnswer));
            }
            if reply.data.is_empty() {
                return Ok(bytes);
            }
            if bytes.len() + reply.data.len() > MAX_CAPABILITIES {
                return Err(anyhow::anyhow!(
                    "monitor capabilities exceed {MAX_CAPABILITIES} bytes"
                )
                .context(Error::NoAnswer));
            }
            bytes.extend_from_slice(&reply.data);
        }
    }
}

// The library can issue other commands, so guard the wire format at the device.
struct Guarded<I>(I);

#[cfg(all(test, target_os = "linux"))]
impl<I> Connection<I> {
    pub(super) fn device(&self) -> &I {
        &self.0.inner_ref().0
    }
}

impl<I> Master for Guarded<I> {
    type Error = io::Error;
}

pub(super) fn check_address(addr: u16, tenbit: bool) -> io::Result<()> {
    if addr != DDC_ADDRESS || tenbit {
        return Err(io::Error::other("DDC/CI slave address refused"));
    }
    Ok(())
}

// IOKit takes the first byte as an offset. Both transports accept the same packets.
pub(super) fn split_packet(packet: &[u8]) -> io::Result<(u8, &[u8])> {
    if let [offset @ 0x51, data @ ..] = packet
        && matches!(
            data,
            [0x82, 0x01, INPUT, _] | [0x84, 0x03, INPUT, 0, _, _] | [0x83, 0xf3, _, _, _]
        )
        && packet.iter().fold(0x6e, |sum, byte| sum ^ byte) == 0
    {
        return Ok((*offset, data));
    }
    Err(io::Error::other("DDC/CI command refused"))
}

impl<I: Address<Error = io::Error>> Address for Guarded<I> {
    fn set_slave_address(&mut self, addr: u16, tenbit: bool) -> io::Result<()> {
        check_address(addr, tenbit)?;
        self.0.set_slave_address(addr, tenbit)
    }
}

impl<I: ReadWrite<Error = io::Error>> ReadWrite for Guarded<I> {
    fn i2c_write(&mut self, packet: &[u8]) -> io::Result<()> {
        split_packet(packet)?;
        self.0.i2c_write(packet)
    }

    fn i2c_read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.0.i2c_read(buffer)?;
        let Some([0x6e, length, body @ ..]) = buffer.get(..read) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "missing DDC/CI reply header",
            ));
        };
        // ddc-i2c indexes the checksum without checking that it fits.
        let payload = (length & 0x7f) as usize;
        if payload >= body.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated DDC/CI reply",
            ));
        }
        // ddc's VCP decoder does not check which feature the reply is for.
        if matches!(&body[..payload], [0x02, _, code, ..] if *code != INPUT) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected DDC/CI feature code",
            ));
        }
        Ok(read)
    }
}

#[cfg(test)]
#[path = "i2c_tests.rs"]
pub(super) mod tests;
