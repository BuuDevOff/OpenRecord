//! Windows: the inputs are Direct3D 11 textures, registered with the
//! session and mapped for the time of a picture.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::fmt;

use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use super::{guard_intact, null_handle, unknown_handle, Handle, Session};
use crate::device::Guard;
use crate::error::{status, Failure};
use crate::sys::{self, Guarded, Plain};

/// A texture registered with a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Registration(Handle);

/// A registered texture mapped as an encoder input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Mapping(pub(super) Handle);

/// What a picture is read from.
pub(crate) type Input = Mapping;

/// The textures of a session.
#[derive(Default)]
pub(crate) struct Inputs {
    /// Registered textures, each with the COM reference that keeps its
    /// address from being reused while it is registered.
    registrations: Vec<(Registration, ID3D11Texture2D)>,
    mappings: Vec<Mapping>,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inputs")
            .field("registrations", &self.registrations.len())
            .field("mappings", &self.mappings.len())
            .finish()
    }
}

impl Inputs {
    /// Whether `input` is one of the session's.
    pub(super) fn holds(&self, input: Input) -> bool {
        self.mappings.contains(&input)
    }
}

impl Session {
    /// Register `texture`, an NV12 texture of the session's device of
    /// `width` × `height` pixels, as an encoder input.
    pub(crate) fn register(
        &mut self,
        guard: &Guard<'_>,
        texture: &ID3D11Texture2D,
        width: u32,
        height: u32,
    ) -> Result<Registration, Failure> {
        let (register, name) = entry!(self.api, register_resource, "nvEncRegisterResource")?;
        self.check_guard(name, guard)?;
        let mut params = Guarded::with_fill(sys::RegisterResource::zeroed(), self.guard_fill);
        params.value.version = sys::version::REGISTER_RESOURCE;
        params.value.resource_type = sys::INPUT_RESOURCE_TYPE_DIRECTX;
        params.value.width = width;
        params.value.height = height;
        params.value.resource_to_register = texture.as_raw();
        params.value.buffer_format = sys::BUFFER_FORMAT_NV12;
        params.value.buffer_usage = sys::BUFFER_USAGE_INPUT_IMAGE;
        // SAFETY: live, initialized encoder; versioned structure followed by
        // slack, naming a live texture kept alive below for as long as it is
        // registered. The guard gives this thread the immediate context.
        let code = unsafe { register(self.encoder.0, params.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &params)?;
        let registration = Registration(Handle(params.value.registered_resource));
        if registration.0 .0.is_null() {
            return Err(null_handle(name));
        }
        self.inputs
            .registrations
            .push((registration, texture.clone()));
        Ok(registration)
    }

    /// Unregister a texture. It must not be mapped.
    pub(crate) fn unregister(
        &mut self,
        guard: &Guard<'_>,
        registration: Registration,
    ) -> Result<(), Failure> {
        let (unregister, name) = entry!(self.api, unregister_resource, "nvEncUnregisterResource")?;
        self.check_guard(name, guard)?;
        let Some(position) = self
            .inputs
            .registrations
            .iter()
            .position(|(known, _)| *known == registration)
        else {
            return Err(unknown_handle(name));
        };
        // SAFETY: live encoder; the handle was registered by this session
        // and is not yet unregistered; the guard gives this thread the
        // context.
        let code = unsafe { unregister(self.encoder.0, registration.0 .0) };
        // The driver forgets the registration either way.
        self.inputs.registrations.swap_remove(position);
        self.check(name, code)
    }

    /// Map a registered texture as the input of the next picture.
    pub(crate) fn map(
        &mut self,
        guard: &Guard<'_>,
        registration: Registration,
    ) -> Result<Mapping, Failure> {
        let (map, name) = entry!(self.api, map_input_resource, "nvEncMapInputResource")?;
        self.check_guard(name, guard)?;
        if !self
            .inputs
            .registrations
            .iter()
            .any(|(known, _)| *known == registration)
        {
            return Err(unknown_handle(name));
        }
        let mut params = Guarded::with_fill(sys::MapInputResource::zeroed(), self.guard_fill);
        params.value.version = sys::version::MAP_INPUT_RESOURCE;
        params.value.registered_resource = registration.0 .0;
        // SAFETY: live encoder; versioned structure followed by slack, naming
        // a resource registered by this session; the guard gives this thread
        // the context.
        let code = unsafe { map(self.encoder.0, params.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &params)?;
        let mapping = Mapping(Handle(params.value.mapped_resource));
        if mapping.0 .0.is_null() {
            return Err(null_handle(name));
        }
        self.inputs.mappings.push(mapping);
        if params.value.mapped_buffer_fmt != sys::BUFFER_FORMAT_NV12 {
            let format = params.value.mapped_buffer_fmt;
            self.unmap(guard, mapping)?;
            return Err(Failure {
                call: name,
                status: status::INVALID_PARAM,
                detail: format!("the texture maps as buffer format {format}, not NV12"),
            });
        }
        Ok(mapping)
    }

    /// Unmap an input once its picture is encoded.
    pub(crate) fn unmap(&mut self, guard: &Guard<'_>, mapping: Mapping) -> Result<(), Failure> {
        let (unmap, name) = entry!(self.api, unmap_input_resource, "nvEncUnmapInputResource")?;
        self.check_guard(name, guard)?;
        let Some(position) = self
            .inputs
            .mappings
            .iter()
            .position(|known| *known == mapping)
        else {
            return Err(unknown_handle(name));
        };
        // SAFETY: live encoder; the mapping was made by this session and is
        // not yet unmapped; the guard gives this thread the context.
        let code = unsafe { unmap(self.encoder.0, mapping.0 .0) };
        self.inputs.mappings.swap_remove(position);
        self.check(name, code)
    }

    /// Release every input left, before the encoder is destroyed.
    pub(super) fn release_inputs(&mut self, encoder: sys::Encoder) {
        if !self.inputs.mappings.is_empty() || !self.inputs.registrations.is_empty() {
            let guard = self.attached.lock();
            if let Some(unmap) = self.api.unmap_input_resource {
                for mapping in self.inputs.mappings.drain(..) {
                    // SAFETY: a mapping of this live session, released once;
                    // the guard gives this thread the context.
                    let _ = unsafe { unmap(encoder, mapping.0 .0) };
                }
            }
            if let Some(unregister) = self.api.unregister_resource {
                for (registration, _texture) in self.inputs.registrations.drain(..) {
                    // SAFETY: a registration of this live session, released
                    // once and after every mapping; the texture is released
                    // after the call.
                    let _ = unsafe { unregister(encoder, registration.0 .0) };
                }
            }
            drop(guard);
        }
    }
}
