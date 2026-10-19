//! QNN HTP backend: load serialized contexts (made on this device with
//! `qnn-context-binary-generator`) and run their graphs on float32 buffers.

use std::{fmt, path::Path};

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error(msg.into()))
}

#[cfg(qnn)]
#[allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code, unsafe_op_in_unsafe_fn, clippy::all)]
mod sys {
    include!(concat!(env!("OUT_DIR"), "/qnn.rs"));
    include!(concat!(env!("OUT_DIR"), "/qnn_ver.rs"));
}

#[cfg(qnn)]
mod imp {
    use super::{Error, err, sys};
    use libloading::Library;
    use std::{
        ffi::{CStr, CString},
        path::Path,
        ptr,
        rc::Rc,
    };

    macro_rules! call {
        ($table:expr, $f:ident ( $($arg:expr),* )) => {{
            let f = $table.$f.ok_or_else(|| Error(concat!(stringify!($f), " is missing").into()))?;
            let rc = unsafe { f($($arg),*) };
            if rc != 0 {
                return err(format!("{} failed: {rc:#x}", stringify!($f)));
            }
        }};
    }

    struct Backend {
        core: sys::Core,
        system: sys::System,
        backend: sys::Qnn_BackendHandle_t,
        device: sys::Qnn_DeviceHandle_t,
        power: Option<(sys::QnnHtpDevice_PerfInfrastructure_t, u32)>,
        _libs: (Library, Library),
    }

    impl Drop for Backend {
        fn drop(&mut self) {
            unsafe {
                if let Some((perf, id)) = self.power {
                    if let Some(f) = perf.destroyPowerConfigId {
                        f(id);
                    }
                }
                if !self.device.is_null() {
                    if let Some(f) = self.core.deviceFree {
                        f(self.device);
                    }
                }
                if let Some(f) = self.core.backendFree {
                    f(self.backend);
                }
            }
        }
    }

    pub struct Htp(Rc<Backend>);

    pub struct Graph {
        backend: Rc<Backend>,
        context: sys::Qnn_ContextHandle_t,
        graph: sys::Qnn_GraphHandle_t,
        inputs: Vec<Tensor>,
        outputs: Vec<Tensor>,
        sys_ctx: sys::QnnSystemContext_Handle_t,
        _blob: Vec<u8>,
    }

    struct Tensor {
        raw: sys::Qnn_Tensor_t,
        name: String,
        len: usize,
        half: bool,
    }

    impl Tensor {
        unsafe fn from(t: &sys::Qnn_Tensor_t) -> Result<Self, Error> {
            let v1 = unsafe { &t.__bindgen_anon_1.v1 };
            if t.version != sys::Qnn_TensorVersion_t_QNN_TENSOR_VERSION_1 && t.version != sys::Qnn_TensorVersion_t_QNN_TENSOR_VERSION_2 {
                return err(format!("tensor version {}", t.version));
            }
            let name = unsafe { CStr::from_ptr(v1.name) }.to_string_lossy().into_owned();
            let half = match v1.dataType {
                sys::Qnn_DataType_t_QNN_DATATYPE_FLOAT_32 => false,
                sys::Qnn_DataType_t_QNN_DATATYPE_FLOAT_16 => true,
                t => return err(format!("tensor {name}: data type {t:#x}, want float32 or float16")),
            };
            let dims = unsafe { std::slice::from_raw_parts(v1.dimensions, v1.rank as usize) };
            Ok(Tensor { raw: *t, name, len: dims.iter().map(|&d| d as usize).product(), half })
        }

        fn bytes(&self) -> usize {
            self.len * if self.half { 2 } else { 4 }
        }

        fn bind(&mut self, data: *mut u8) {
            let size = self.bytes() as u32;
            let v1 = unsafe { &mut self.raw.__bindgen_anon_1.v1 };
            v1.memType = sys::Qnn_TensorMemType_t_QNN_TENSORMEMTYPE_RAW;
            v1.__bindgen_anon_1.clientBuf = sys::Qnn_ClientBuffer_t { data: data.cast(), dataSize: size };
        }
    }

    /// Votes the HTP clocks and buses to their maximum with DCVS and sleep off, as
    /// `qnn-net-run --perf_profile burst` does; without it a graph runs several times slower.
    fn burst(core: &sys::Core) -> Result<(sys::QnnHtpDevice_PerfInfrastructure_t, u32), Error> {
        let mut infra: sys::QnnDevice_Infrastructure_t = ptr::null_mut();
        call!(core, deviceGetInfrastructure(&mut infra));
        let perf = unsafe { (*infra).__bindgen_anon_1.perfInfra };
        let mut id = 0;
        call!(perf, createPowerConfigId(0, 0, &mut id));
        let max = sys::QnnHtpPerfInfrastructure_VoltageCorner_t_DCVS_VOLTAGE_VCORNER_MAX_VOLTAGE_CORNER;
        let mut dcvs = sys::QnnHtpPerfInfrastructure_PowerConfig_t::default();
        dcvs.option = sys::QnnHtpPerfInfrastructure_PowerConfigOption_t_QNN_HTP_PERF_INFRASTRUCTURE_POWER_CONFIGOPTION_DCVS_V3;
        dcvs.__bindgen_anon_1.dcvsV3Config = sys::QnnHtpPerfInfrastructure_DcvsV3_t {
            contextId: id,
            setDcvsEnable: 1,
            dcvsEnable: 0,
            powerMode: sys::QnnHtpPerfInfrastructure_PowerMode_t_QNN_HTP_PERF_INFRASTRUCTURE_POWERMODE_PERFORMANCE_MODE,
            setSleepLatency: 1,
            sleepLatency: 40,
            setSleepDisable: 1,
            sleepDisable: 1,
            setBusParams: 1,
            busVoltageCornerMin: max,
            busVoltageCornerTarget: max,
            busVoltageCornerMax: max,
            setCoreParams: 1,
            coreVoltageCornerMin: max,
            coreVoltageCornerTarget: max,
            coreVoltageCornerMax: max,
        };
        let mut latency = sys::QnnHtpPerfInfrastructure_PowerConfig_t::default();
        latency.option = sys::QnnHtpPerfInfrastructure_PowerConfigOption_t_QNN_HTP_PERF_INFRASTRUCTURE_POWER_CONFIGOPTION_RPC_CONTROL_LATENCY;
        latency.__bindgen_anon_1.rpcControlLatencyConfig = 100;
        let mut polling = sys::QnnHtpPerfInfrastructure_PowerConfig_t::default();
        polling.option = sys::QnnHtpPerfInfrastructure_PowerConfigOption_t_QNN_HTP_PERF_INFRASTRUCTURE_POWER_CONFIGOPTION_RPC_POLLING_TIME;
        polling.__bindgen_anon_1.rpcPollingTimeConfig = 9999;
        let mut list = [&dcvs as *const _, &latency as *const _, &polling as *const _, ptr::null()];
        call!(perf, setPowerConfig(id, list.as_mut_ptr()));
        Ok((perf, id))
    }

    impl Htp {
        /// `lib_dir` holds libQnnHtp.so, libQnnSystem.so, the HTP stub and libcdsprpc.so; the
        /// skel the DSP loads is found through ADSP_LIBRARY_PATH, which the caller sets.
        pub fn open(lib_dir: &Path) -> Result<Htp, Error> {
            let load = |name: &str| unsafe { Library::new(lib_dir.join(name)) }.map_err(|e| Error(format!("{name}: {e}")));
            let core_lib = load("libQnnHtp.so")?;
            let sys_lib = load("libQnnSystem.so")?;
            let core = unsafe {
                let get: libloading::Symbol<unsafe extern "C" fn(*mut *mut *const sys::QnnInterface_t, *mut u32) -> sys::Qnn_ErrorHandle_t> =
                    core_lib.get(b"QnnInterface_getProviders").map_err(|e| Error(e.to_string()))?;
                let (mut list, mut n) = (ptr::null_mut(), 0);
                if get(&mut list, &mut n) != 0 || n == 0 {
                    return err("QnnInterface_getProviders found no provider");
                }
                *sys::core(&**list)
            };
            let system = unsafe {
                let get: libloading::Symbol<unsafe extern "C" fn(*mut *mut *const sys::QnnSystemInterface_t, *mut u32) -> sys::Qnn_ErrorHandle_t> =
                    sys_lib.get(b"QnnSystemInterface_getProviders").map_err(|e| Error(e.to_string()))?;
                let (mut list, mut n) = (ptr::null_mut(), 0);
                if get(&mut list, &mut n) != 0 || n == 0 {
                    return err("QnnSystemInterface_getProviders found no provider");
                }
                *sys::system(&**list)
            };
            let mut backend = ptr::null_mut();
            call!(core, backendCreate(ptr::null_mut(), ptr::null_mut(), &mut backend));
            let mut device = ptr::null_mut();
            call!(core, deviceCreate(ptr::null_mut(), ptr::null_mut(), &mut device));
            let power = burst(&core).ok();
            Ok(Htp(Rc::new(Backend { core, system, backend, device, power, _libs: (core_lib, sys_lib) })))
        }

        pub fn load(&self, context: &Path) -> Result<Graph, Error> {
            let b = &self.0;
            let mut blob = std::fs::read(context).map_err(|e| Error(format!("{}: {e}", context.display())))?;
            let mut sys_ctx = ptr::null_mut();
            call!(b.system, systemContextCreate(&mut sys_ctx));
            let mut info: *const sys::QnnSystemContext_BinaryInfo_t = ptr::null();
            let mut info_size = 0;
            call!(b.system, systemContextGetBinaryInfo(sys_ctx, blob.as_mut_ptr().cast(), blob.len() as u64, &mut info, &mut info_size));
            let (num, graphs) = unsafe {
                let i = &*info;
                match i.version {
                    sys::QnnSystemContext_BinaryInfoVersion_t_QNN_SYSTEM_CONTEXT_BINARY_INFO_VERSION_1 => {
                        (i.__bindgen_anon_1.contextBinaryInfoV1.numGraphs, i.__bindgen_anon_1.contextBinaryInfoV1.graphs)
                    }
                    sys::QnnSystemContext_BinaryInfoVersion_t_QNN_SYSTEM_CONTEXT_BINARY_INFO_VERSION_2 => {
                        (i.__bindgen_anon_1.contextBinaryInfoV2.numGraphs, i.__bindgen_anon_1.contextBinaryInfoV2.graphs)
                    }
                    sys::QnnSystemContext_BinaryInfoVersion_t_QNN_SYSTEM_CONTEXT_BINARY_INFO_VERSION_3 => {
                        (i.__bindgen_anon_1.contextBinaryInfoV3.numGraphs, i.__bindgen_anon_1.contextBinaryInfoV3.graphs)
                    }
                    v => return err(format!("context binary info version {v}")),
                }
            };
            if num != 1 {
                return err(format!("{}: {num} graphs, want 1", context.display()));
            }
            let (name, ins, outs) = unsafe {
                let g = &*graphs;
                let v = &g.__bindgen_anon_1;
                let (name, ni, i, no, o) = match g.version {
                    sys::QnnSystemContext_GraphInfoVersion_t_QNN_SYSTEM_CONTEXT_GRAPH_INFO_VERSION_1 => {
                        let x = &v.graphInfoV1;
                        (x.graphName, x.numGraphInputs, x.graphInputs, x.numGraphOutputs, x.graphOutputs)
                    }
                    sys::QnnSystemContext_GraphInfoVersion_t_QNN_SYSTEM_CONTEXT_GRAPH_INFO_VERSION_2 => {
                        let x = &v.graphInfoV2;
                        (x.graphName, x.numGraphInputs, x.graphInputs, x.numGraphOutputs, x.graphOutputs)
                    }
                    sys::QnnSystemContext_GraphInfoVersion_t_QNN_SYSTEM_CONTEXT_GRAPH_INFO_VERSION_3 => {
                        let x = &v.graphInfoV3;
                        (x.graphName, x.numGraphInputs, x.graphInputs, x.numGraphOutputs, x.graphOutputs)
                    }
                    v => return err(format!("graph info version {v}")),
                };
                let tensors = |p: *mut sys::Qnn_Tensor_t, n: u32| -> Result<Vec<Tensor>, Error> {
                    std::slice::from_raw_parts(p, n as usize).iter().map(|t| Tensor::from(t)).collect()
                };
                (CString::from(CStr::from_ptr(name)), tensors(i, ni)?, tensors(o, no)?)
            };
            let mut context_h = ptr::null_mut();
            call!(b.core, contextCreateFromBinary(b.backend, b.device, ptr::null_mut(), blob.as_mut_ptr().cast(), blob.len() as u64, &mut context_h, ptr::null_mut()));
            let mut graph = ptr::null_mut();
            call!(b.core, graphRetrieve(context_h, name.as_ptr(), &mut graph));
            Ok(Graph { backend: b.clone(), context: context_h, graph, inputs: ins, outputs: outs, sys_ctx, _blob: blob })
        }
    }

    impl Graph {
        pub fn input_len(&self, name: &str) -> Option<usize> {
            self.inputs.iter().find(|t| t.name == name).map(|t| t.len)
        }

        pub fn output_len(&self, name: &str) -> Option<usize> {
            self.outputs.iter().find(|t| t.name == name).map(|t| t.len)
        }

        /// Runs the graph once. Every graph input must be given by name with exactly its
        /// element count; every output is returned by name.
        pub fn run(&mut self, inputs: &[(&str, &[f32])]) -> Result<Vec<(String, Vec<f32>)>, Error> {
            let mut held: Vec<Vec<u8>> = Vec::with_capacity(self.inputs.len());
            for t in &mut self.inputs {
                let Some((_, data)) = inputs.iter().find(|(n, _)| *n == t.name) else {
                    return err(format!("input {} not given", t.name));
                };
                if data.len() != t.len {
                    return err(format!("input {}: {} values, want {}", t.name, data.len(), t.len));
                }
                let bytes: Vec<u8> = if t.half {
                    data.iter().flat_map(|&v| half::f16::from_f32(v).to_le_bytes()).collect()
                } else {
                    data.iter().flat_map(|&v| v.to_le_bytes()).collect()
                };
                held.push(bytes);
                t.bind(held.last_mut().unwrap().as_mut_ptr());
            }
            let mut outs: Vec<Vec<u8>> = self.outputs.iter().map(|t| vec![0; t.bytes()]).collect();
            for (t, o) in self.outputs.iter_mut().zip(&mut outs) {
                t.bind(o.as_mut_ptr());
            }
            let ins: Vec<sys::Qnn_Tensor_t> = self.inputs.iter().map(|t| t.raw).collect();
            let mut out_raw: Vec<sys::Qnn_Tensor_t> = self.outputs.iter().map(|t| t.raw).collect();
            call!(self.backend.core, graphExecute(self.graph, ins.as_ptr(), ins.len() as u32, out_raw.as_mut_ptr(), out_raw.len() as u32, ptr::null_mut(), ptr::null_mut()));
            Ok(self
                .outputs
                .iter()
                .zip(outs)
                .map(|(t, o)| {
                    let v = if t.half {
                        o.chunks_exact(2).map(|b| half::f16::from_le_bytes([b[0], b[1]]).to_f32()).collect()
                    } else {
                        o.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
                    };
                    (t.name.clone(), v)
                })
                .collect())
        }
    }

    impl Drop for Graph {
        fn drop(&mut self) {
            unsafe {
                if let Some(f) = self.backend.core.contextFree {
                    f(self.context, ptr::null_mut());
                }
                if let Some(f) = self.backend.system.systemContextFree {
                    f(self.sys_ctx);
                }
            }
        }
    }
}

#[cfg(not(qnn))]
mod imp {
    use super::{Error, err};
    use std::path::Path;

    pub struct Htp;
    pub struct Graph;

    impl Htp {
        pub fn open(_: &Path) -> Result<Htp, Error> {
            err("built without QNN_SDK_ROOT: no HTP backend")
        }
        pub fn load(&self, _: &Path) -> Result<Graph, Error> {
            unreachable!()
        }
    }

    impl Graph {
        pub fn input_len(&self, _: &str) -> Option<usize> {
            unreachable!()
        }
        pub fn output_len(&self, _: &str) -> Option<usize> {
            unreachable!()
        }
        pub fn run(&mut self, _: &[(&str, &[f32])]) -> Result<Vec<(String, Vec<f32>)>, Error> {
            unreachable!()
        }
    }
}

pub use imp::{Graph, Htp};

pub const AVAILABLE: bool = cfg!(qnn);

/// Points the DSP loader at `dsp_dir` (the HTP skel). Must run before [`Htp::open`] and
/// while no other thread reads the environment.
pub unsafe fn set_dsp_path(dsp_dir: &Path) {
    for key in ["ADSP_LIBRARY_PATH", "DSP_LIBRARY_PATH"] {
        unsafe { std::env::set_var(key, dsp_dir) };
    }
}
