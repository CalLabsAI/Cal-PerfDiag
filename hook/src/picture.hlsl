// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
// Draws the overlay's picture over the viewport, which is exactly as large as the picture.
// The compiled forms are in this folder. After a change, make them again with
// `.\build.ps1 test --package perfdiag-hook shaders -- --ignored`
Texture2D<float4> picture : register(t0);

void corner(uint id : SV_VertexID, out float2 at : AT, out float4 place : SV_Position) {
    at = float2(id & 1, id >> 1);
    place = float4(at.x * 2 - 1, 1 - at.y * 2, 0, 1);
}

float4 read(float2 at) {
    uint w, h;
    picture.GetDimensions(w, h);
    return picture.Load(int3(at * float2(w, h), 0));
}

/// The picture's colours are already multiplied by its alpha, which has to wait until after the conversion.
float3 light(float4 c) {
    float3 v = c.rgb / max(c.a, 1.0 / 255);
    return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4);
}

// Ordinary screens, where the numbers go straight through.
float4 plain(float2 at : AT) : SV_Target { return read(at); }

// Back buffers that hold light instead of sRGB numbers.
float4 linear_(float2 at : AT) : SV_Target {
    float4 c = read(at);
    return float4(light(c) * c.a, c.a);
}

// The same on an HDR screen, where 1 means 80 nits. White is drawn at 200 nits.
float4 bright(float2 at : AT) : SV_Target {
    float4 c = read(at);
    return float4(light(c) * 2.5 * c.a, c.a);
}

// HDR10: wide colours, coded with the PQ curve. White is 200 nits here too.
float4 hdr10(float2 at : AT) : SV_Target {
    float4 c = read(at);
    float3x3 wide = { 0.6274, 0.3293, 0.0433, 0.0691, 0.9195, 0.0114, 0.0164, 0.0880, 0.8956 };
    float3 p = pow(saturate(mul(wide, light(c)) * 0.02), 0.1593017578125);
    return float4(pow((0.8359375 + 18.8515625 * p) / (1 + 18.6875 * p), 78.84375) * c.a, c.a);
}
