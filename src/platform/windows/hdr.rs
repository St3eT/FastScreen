//! Pictures of HDR monitors. There, ordinary white is not the brightest colour,
//! so pictures are taken in high precision and brought back to the usual range.

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW};
use windows::core::{Interface, PCSTR, s};

use super::video::size;
use crate::recorder::Res;

/// One triangle covers everything. Every point is read from its own place.
const SHADER: &str = "
Texture2D<float4> picture : register(t0);
cbuffer Numbers : register(b0) { int2 corner; float white; float unused; };
float4 vs(uint i : SV_VertexID) : SV_Position { return float4(i == 2 ? 3 : -1, i == 1 ? 3 : -1, 0, 1); }
float4 ps(float4 at : SV_Position) : SV_Target {
    float3 c = saturate(picture.Load(int3(int2(at.xy) + corner, 0)).rgb / white);
    return float4(c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055, 1);
}";

/// Brightness of ordinary white on an HDR monitor, `None` on others. One is 80 nits.
pub fn white(monitor: isize) -> Option<f32> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let cards = (0..).map_while(|i| factory.EnumAdapters1(i).ok());
        let mut outputs = cards.flat_map(|card| (0..).map_while(move |i| card.EnumOutputs(i).ok()));
        let desc = outputs.find_map(|o| o.cast::<IDXGIOutput6>().ok()?.GetDesc1().ok().filter(|d| d.Monitor.0 as isize == monitor))?;
        (desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020).then(|| level(monitor).unwrap_or(2.5))
    }
}

/// What the user chose with the slider "SDR content brightness".
fn level(monitor: isize) -> Option<f32> {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(HMONITOR(monitor as *mut _), (&raw mut info).cast::<MONITORINFO>()).ok().ok()?;
        let (mut paths, mut modes) = (0, 0);
        (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) == ERROR_SUCCESS).then_some(())?;
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None) == ERROR_SUCCESS).then_some(())?;
        path[..paths as usize].iter().find_map(|p| {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            name.header.size = size_of_val(&name) as u32;
            (name.header.adapterId, name.header.id) = (p.sourceInfo.adapterId, p.sourceInfo.id);
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0 || name.viewGdiDeviceName != info.szDevice {
                return None;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            white.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
            white.header.size = size_of_val(&white) as u32;
            (white.header.adapterId, white.header.id) = (p.targetInfo.adapterId, p.targetInfo.id);
            (DisplayConfigGetDeviceInfo(&mut white.header) == 0 && white.SDRWhiteLevel > 0).then_some(white.SDRWhiteLevel as f32 / 1000.0)
        })
    }
}

/// Turns pictures of high precision into ordinary ones.
pub struct Tone {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    numbers: ID3D11Buffer,
    white: f32,
}

fn compile(entry: PCSTR, version: PCSTR) -> Res<Vec<u8>> {
    unsafe {
        let mut code: Option<ID3DBlob> = None;
        D3DCompile(SHADER.as_ptr().cast(), SHADER.len(), None, None, None, entry, version, 0, 0, &mut code, None)?;
        let code = code.ok_or("no shader")?;
        Ok(std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec())
    }
}

impl Tone {
    pub fn new(device: &ID3D11Device, white: f32) -> Res<Tone> {
        unsafe {
            let (mut vertex, mut pixel, mut numbers) = (None, None, None);
            device.CreateVertexShader(&compile(s!("vs"), s!("vs_4_0"))?, None, Some(&mut vertex))?;
            device.CreatePixelShader(&compile(s!("ps"), s!("ps_4_0"))?, None, Some(&mut pixel))?;
            let desc = D3D11_BUFFER_DESC { ByteWidth: 16, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&desc, None, Some(&mut numbers))?;
            Ok(Tone { vertex: vertex.ok_or("no shader")?, pixel: pixel.ok_or("no shader")?, numbers: numbers.ok_or("no buffer")?, white })
        }
    }

    /// Fills `to` with the part of `from` that starts at `corner`.
    pub fn convert(&self, from: &ID3D11Texture2D, to: &ID3D11Texture2D, corner: (i32, i32)) -> Res<()> {
        unsafe {
            let device = to.GetDevice()?;
            let c = device.GetImmediateContext()?;
            let (mut source, mut target) = (None, None);
            device.CreateShaderResourceView(from, None, Some(&mut source))?;
            device.CreateRenderTargetView(to, None, Some(&mut target))?;
            let numbers = [corner.0 as u32, corner.1 as u32, self.white.to_bits(), 0];
            c.UpdateSubresource(&self.numbers, 0, None, numbers.as_ptr().cast(), 0, 0);
            let (w, h) = size(to);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.PSSetShader(&self.pixel, None);
            c.PSSetShaderResources(0, Some(&[source]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.numbers.clone())]));
            c.OMSetRenderTargets(Some(&[target]), None);
            c.Draw(3, 0);
            // Otherwise the pictures stay in use.
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::windows::video::texture;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use windows::Win32::Graphics::Dxgi::Common::*;

    #[test]
    fn white_is_white_and_brighter_things_do_not_overflow() {
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None).unwrap();
            let device = device.unwrap();
            // Ordinary white is 2.5 here. The first column is left out.
            let pixels: [[f32; 4]; 5] = [[9.0; 4], [2.5, 0.0, 0.0, 1.0], [1.25, 1.25, 1.25, 1.0], [8.0, 2.5, -1.0, 1.0], [0.0025, 0.0, 0.0, 1.0]];
            let desc = D3D11_TEXTURE2D_DESC {
                Width: 5,
                Height: 1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let data = D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr().cast(), SysMemPitch: 80, SysMemSlicePitch: 0 };
            let mut from = None;
            device.CreateTexture2D(&desc, Some(&data), Some(&mut from)).unwrap();
            let to = texture(&device, 4, 1).unwrap();
            Tone::new(&device, 2.5).unwrap().convert(&from.unwrap(), &to, (1, 0)).unwrap();

            let mut read = D3D11_TEXTURE2D_DESC::default();
            to.GetDesc(&mut read);
            (read.Usage, read.BindFlags, read.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            let mut copy = None;
            device.CreateTexture2D(&read, None, Some(&mut copy)).unwrap();
            let copy = copy.unwrap();
            let c = device.GetImmediateContext().unwrap();
            c.CopyResource(&copy, &to);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
            let out = std::slice::from_raw_parts(map.pData.cast::<[u8; 4]>(), 4);
            assert_eq!(out, [[0, 0, 255, 255], [188, 188, 188, 255], [0, 255, 255, 255], [0, 0, 3, 255]]);
        }
    }
}
