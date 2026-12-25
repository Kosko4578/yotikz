// The final picture: the title's last full-screen pass (one triangle, vertex program 7affbd5bbaa830f3, no depth
// test, no blend), for its two programs: 6318f669e4f17d65, with the motion blur's picture over the sharp one
// (MOTION_BLUR 1), and 7c649c422f6208e4, without. From the upscaled picture in linear light to the display's
// colours: the tints down and across the picture, the darkening towards its edges, the local contrast from the
// bilateral grid, the glow, the grading's tables of colours (or the film curve without them), the two overlays, the
// colours that leave what is dark, the noise that hides the display's steps.
//
// It computes what the translation computes, written once more from its meaning: what the console's code does lane by
// lane with waves and scalar registers is a value read once here, and a branch the console takes for a whole wave is a
// branch on the same constant. Against the translation on random inputs the largest difference is 2 steps of 1023
// where a table of colours is read (the card's rounding of a filter's weights), 0 elsewhere. Its constants
// are read through the heap's constant windows (README, "Descriptors"): both programs are in `by_hash::WINDOWS`.
//
// One addition, the layer's: the sharpening of the upscaled picture (`sharpened`), which was a pass of its own.

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };   // ud[2].x table A (dword 8), .y table B (dword 9)
ByteAddressBuffer lists : register(t252, space1);           // the tables' lists of view slots
ByteAddressBuffer shifts : register(t253, space1);          // per slot, the raw view's shift
SamplerState nearest : register(s0, space0);
SamplerState smooth : register(s1, space0);
SamplerState smooth2 : register(s2, space0);

static const uint LAST = 999999u;                           // the heap's null slot
static const uint WINDOWS = 606785u;                        // the slot of constant window 0

uint word(uint table, uint at) { return lists.Load(((table + at) >> 5u) << 2u); }
uint slot(uint table, uint at) { return min(word(table, at), LAST); }
Texture2D<float4> tex2(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }
Texture1D<float4> tex1(uint i) { Texture1D<float4> r = ResourceDescriptorHeap[i]; return r; }
Texture3D<float4> tex3(uint i) { Texture3D<float4> r = ResourceDescriptorHeap[i]; return r; }
Texture2DArray<float4> layers(uint i) { Texture2DArray<float4> r = ResourceDescriptorHeap[i]; return r; }
Buffer<float4> elements(uint i) { Buffer<float4> r = ResourceDescriptorHeap[i]; return r; }
ByteAddressBuffer raw(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }

// A constant view of a table, read as a constant buffer: a window on the title's graphics heap (64 KiB, one each
// 32 KiB) and the view's first row in it, or the second of the pair of slots its word names.
struct Rows { float4 row[4096]; };
ConstantBuffer<Rows> window(uint i) { ConstantBuffer<Rows> r = ResourceDescriptorHeap[i]; return r; }
struct Constants { uint slot; uint row; };
Constants constants(uint word)
{
    Constants c; bool in_heap = (word >> 31u) != 0u; uint units = word & 0x7fffffffu;
    c.slot = in_heap ? WINDOWS + (units >> 11u) : min(word + 1u, LAST); c.row = in_heap ? units & 2047u : 0u; return c;
}
#define ROW(c, at) window((c).slot).row[(c).row + ((at##u) >> 4u)]

float luminance(float3 c) { return dot(c, float3(0.2125f, 0.7154f, 0.0721f)); }

struct In { noperspective float4 at : SV_Position; float4 uv : TEXCOORD0; float log_exposure : TEXCOORD1; };

// The layer's sharpening of the upscaled picture (`yotikz-gpu` `sharpen.rs`): its strength, 0 to 1, is a dword of the
// table of shifts past every slot's, 0 where the upscaler sharpens or nothing is asked. Against the four pixels
// around, on a scale as the eye's: nothing in the dark (under some 10 of the display's 255 steps, all of it from
// 60 on), where it would raise the grain of what has no history; little past the values around, so no bright
// outlines; half on a pixel that stands alone. (Drawn pictures softened as an upscaler's are came closest to
// themselves again with an `amount` of 1.6 to 2.4: a strength of 0.4 to 0.6.)
static const uint STRENGTH = 2000000u;
float eye(float light) { return sqrt(light / (1.0f + light)); }
float3 sharpened(Texture2D<float4> picture, float2 uv, float exposure)
{
    float3 c = picture.Sample(smooth, uv).xyz;
    float strength = asfloat(shifts.Load(STRENGTH << 2u));
    if (strength > 0.0f)
    {
        const float3 LIGHT = float3(0.0f, 1.0f, 0.0f);
        float2 half_texel = 0.5f * float2(ddx_coarse(uv.x), ddy_coarse(uv.y));
        float4 before = picture.GatherGreen(smooth, uv - half_texel), after = picture.GatherGreen(smooth, uv + half_texel);
        float4 around = float4(before.z, before.x, after.z, after.x);
        around = max(0.0f, around * exposure); around = sqrt(around / (1.0f + around));
        float own = eye(max(0.0f, dot(c, LIGHT) * exposure));
        float mean = dot(around, 0.25f);
        float low = min(own, min(min(around.x, around.y), min(around.z, around.w))), high = max(own, max(max(around.x, around.y), max(around.z, around.w)));
        float span = high - low, detail = own - mean;
        float amount = 4.0f * strength * smoothstep(0.1f, 0.25f, mean) * (1.0f - 0.5f * saturate(abs(detail) / max(1e-5f, span)));
        float to = clamp(mad(amount, detail, own), max(0.0f, low - 0.3f * span), min(0.999f, high + 0.3f * span));
        float2 squares = float2(to, own) * float2(to, own);
        c *= squares.x * (1.0f - squares.y) / max(1e-7f, squares.y * (1.0f - squares.x));
    }
    return c;
}

// The tint across the picture: three colours along one side, `a` at 0, `b` between, `c` at 1.
float3 tint(float3 a, float3 b, float3 c, float middle, float from_a, float to_c, float t)
{
    float3 mid = mad(middle, mad(a + c, 0.5f, -b), b);
    float3 low = mad(mid - a, from_a, a), high = mad(c - mid, to_c, mid);
    return mad(high - low, t, low);
}

float4 main(In i) : SV_Target0
{
    float2 uv = i.uv.xy;
    uint A = ud[2].x, B = ud[2].y;
    Constants k = constants(word(B, 0x540u));
    float4 k510 = ROW(k, 0x510);
    bool tables = asuint(k510.y) != 0u;

    float4 k290 = ROW(k, 0x290), k2a0 = ROW(k, 0x2a0), k2b0 = ROW(k, 0x2b0), k2c0 = ROW(k, 0x2c0), k2d0 = ROW(k, 0x2d0);
    float4 k2e0 = ROW(k, 0x2e0), k2f0 = ROW(k, 0x2f0), k300 = ROW(k, 0x300), k310 = ROW(k, 0x310);
    float least = ROW(k, 0x320).x;

    Texture2D<float4> levels = tex2(slot(B, 0x80u));
    float3 l2 = levels.Load(int3(2, 0, 0)).xyz, l3 = levels.Load(int3(3, 0, 0)).xyz;
    float3 across_v = tint(max(least, mad(k2c0.z, l2.x, k290.xyz)), max(least, mad(k2c0.w, l2.y, k2a0.xyz)), max(least, mad(k2d0.x, l2.z, k2b0.xyz)),
                           k310.z, saturate(k290.w + saturate(k2c0.y * uv.y)), saturate(saturate(k2c0.x * saturate(uv.y - k2a0.w)) - k2b0.w), uv.y);
    float3 across_u = tint(max(least, mad(k300.w, l3.x, k2d0.yzw)), max(least, mad(k310.x, l3.y, k2e0.yzw)), max(least, mad(k310.y, l3.z, k2f0.yzw)),
                           k310.w, saturate(k2e0.x + saturate(k300.z * uv.x)), saturate(saturate(k300.y * saturate(uv.x - k2f0.x)) - k300.x), uv.x);

    uint scale_word = word(A, 0x80u);
    float scale = asfloat(raw(min(scale_word, LAST)).Load(shifts.Load(scale_word << 2u)));
    float3 c = sharpened(tex2(slot(B, 0x4c0u)), uv, scale * i.uv.z);
#if MOTION_BLUR
    float4 blurred = tex2(slot(B, 0x140u)).SampleLevel(smooth2, uv, 0.0f);
    c = mad(1.0f - blurred.w, c, blurred.xyz);
#endif
    c = c * across_v * across_u;

    // The darkening towards the edges.
    float4 k260 = ROW(k, 0x260);
    bool edges = asuint(k260.w) != 0u;
    float edge = 0.0f;
    if (edges)
    {
        float4 k250 = ROW(k, 0x250), k270 = ROW(k, 0x270), k280 = ROW(k, 0x280);
        float2 d = uv - k250.xy;
        float2 r = k250.zw * float2(dot(k270.xy, d), dot(k270.zw, d));
        float e = max(0.0f, k280.w * (dot(r, r) - k280.x));
        edge = k260.w * (e < 1.0f ? 1.0f - exp2(-10.0f * e) : 0.99805f + (e > 1.0f ? exp2(10.0f * (e - 2.0f)) : 0.0f));
    }
    float2 k050 = ROW(k, 0x050).xy;
    if (asuint(k050.x) != 0u)
        c = lerp(c, tex2(slot(B, 0x480u)).Sample(smooth, uv).xyz, saturate(mad(saturate(edge), k050.y, k050.x)));

    c *= scale;
    float lum = luminance(c);

    if (edges) c = mad(mad(k260.xyz, c, -c), edge, c);

    // The pixel's noise: one of 32 layers a frame.
    uint frame_word = word(A, 0xc0u);
    uint layer = raw(min(frame_word, LAST)).Load(0x5f0u + shifts.Load(frame_word << 2u)) & 31u;
    Texture2DArray<float4> noise = layers(slot(A, 0x2a0u));
    uint2 p = uint2(i.at.xy) & 63u;
    float n = noise.Load(int4(p, layer, 0)).x * 2.0f - 1.0f;

    if (tables)
    {
        // The local contrast, from the bilateral grid.
        float4 k3c0 = ROW(k, 0x3c0);
        float gain = 1.0f;
        if (asuint(k3c0.x) != 0u)
        {
            float2 ends = log2(1e-8f + levels.Load(int3(4, 0, 0)).yz);
            float ev = log2(i.uv.z), own = log2(1e-8f + lum);
            float2 cell = tex3(slot(B, 0x4a0u)).Sample(smooth, float3(uv, mad(0.96875f * (own - ends.x), 1.0f / max(1e-8f, ends.y - ends.x), 0.015625f))).xy;
            float wide = tex2(slot(B, 0x3a0u)).Sample(smooth, uv).x;
            float base = cell.y < 0.001f ? wide : cell.x / cell.y;
            float all = ev + own, flat = mad(ROW(k, 0x3d0).x, wide - base, base + ev);
            float over = 2.473931f + flat;
            gain = exp2(mad(over > 0.0f ? k3c0.z : k3c0.y, over, mad(k3c0.w, all - flat, -2.473931f - all)));
        }
        // The glow, its place moved by the noise.
        float2 k040 = ROW(k, 0x040).xy;
        float2 texel = ROW(constants(word(B, 0x520u)), 0x40).xy;
        float2 jitter = float2(n, noise.Load(int4(p.yx, layer, 0)).x * 2.0f - 1.0f);
        float3 glow = tex2(slot(B, 0x4e0u)).Sample(smooth2, mad(texel * k040.y, jitter, uv)).xyz;
        c = max(0.0f, mad(k040.x, scale * glow, gain * c) * i.uv.z);
        float3 k520 = ROW(k, 0x520).xyz;
        if (asuint(k520.y) != 0u) c = k520.x * exp2(k510.w * log2(c / k520.x));
        float3 k500 = ROW(k, 0x500).xyz;
        if (asuint(k500.x) != 0u)
        {
            float4 k530 = ROW(k, 0x530); float2 k540 = ROW(k, 0x540).xy;
            Texture1D<float4> curve = tex1(slot(B, 0x2c0u));
            float3 at = mad(k500.y, c, k500.z);
            float3 bent = float3(curve.SampleLevel(smooth, at.x, 0.0f).x, curve.SampleLevel(smooth, at.y, 0.0f).x, curve.SampleLevel(smooth, at.z, 0.0f).x);
            bent = select(c > k530.y, mad(k540.y, c - k530.y, k530.w), bent);
            c = select(c < k530.x, mad(k540.x, c - k530.x, k530.z), bent);
        }
        // The grading, in the logarithm of the colour.
        float3 g = tex3(slot(B, 0x240u)).SampleLevel(smooth, mad(0.06926408f, log2(0.003105052f + c), 0.5922052f), 0.0f).xyz;
        uint far_word = word(B, 0x60u); uint far_shift = shifts.Load(far_word << 2u);
        ByteAddressBuffer by_distance = raw(min(far_word, LAST));
        if (int(by_distance.Load(far_shift)) >= 1)
        {
            float2 k000 = ROW(k, 0x000).zw;
            float distance = k000.x / (k000.y + 1.0f - tex2(slot(B, 0x400u)).SampleLevel(nearest, uv, 0.0f).x);
            float4 f1 = asfloat(by_distance.Load4(far_shift + 16u)), f2 = asfloat(by_distance.Load4(far_shift + 32u)); float2 f3 = asfloat(by_distance.Load2(far_shift + 48u));
            float w1 = saturate(f2.x + (f1.z > distance ? saturate((distance - f1.x) * f1.y) : saturate(1.0f - f1.w * (distance - f1.z))));
            float w2 = saturate(f3.y + (f2.w > distance ? saturate((distance - f2.y) * f2.z) : saturate(1.0f - f3.x * (distance - f2.w))));
            g = lerp(g, tex3(slot(B, 0x300u)).SampleLevel(smooth, mad(0.969697f, g, 0.01515152f), 0.0f).xyz, w1);
            float3 mask = tex2(slot(B, 0x460u)).Sample(smooth, uv).xyz;
            g = lerp(g, tex3(slot(B, 0xc0u)).SampleLevel(smooth, mad(0.969697f, g, 0.01515152f), 0.0f).xyz, w2 * dot(mask, float3(0.2126f, 0.7152f, 0.0722f)));
        }
        // To the display. The title turns g to light and back to the same logarithm.
        c = tex3(slot(B, 0x3e0u)).SampleLevel(smooth, mad((k520.z - 1.0f) / k520.z, g, 0.5f / k520.z), 0.0f).xyz;
    }
    else
    {
        // The exposure: the picture's, or one that follows the light around the pixel and the pixel's own.
        float exposure = i.uv.z;
        bool measured = asuint(ROW(k, 0x410).x) != 0u;
        float2 weights;
        if (measured) weights = elements(slot(B, 0x0u)).Load(0u).xy; else weights = ROW(k, 0x3e0).zw;
        weights = saturate(weights);
        if ((asuint(weights.x) | asuint(weights.y)) != 0u)
        {
            float3 around = tex2(slot(B, 0x100u)).Sample(smooth, uv).xyz * scale;
            float2 k434 = ROW(k, 0x430).yz;
            float2 l = float2(clamp(luminance(around), k434.x, k434.y), lum), e;
            float4 k3f0 = ROW(k, 0x3f0), k420 = ROW(k, 0x420);
            if (measured)
            {
                float4 k400 = ROW(k, 0x400);
                e = log2(k400.x / max(1e-6f, l));
                float2 more = k400.z;
                if (asuint(k400.w) == 0u)
                {
                    Texture1D<float4> by_level = tex1(slot(B, 0x1c0u));
                    float2 t = (clamp(e, k3f0.x, k3f0.y) - k3f0.x) / (k3f0.y - k3f0.x);
                    more = clamp(float2(by_level.SampleLevel(smooth, t.x, 0.0f).x, by_level.SampleLevel(smooth, t.y, 0.0f).x), k3f0.z, k3f0.w);
                }
                e = mad(k400.y, more, e);
            }
            else
            {
                float4 k380 = ROW(k, 0x380); float k390 = ROW(k, 0x390).x;
                e = k380.y * 0.6931472f * log2(k380.w + l) + (k380.z + (k390 * l - 10.0f));
            }
            e = clamp(e, k420.x, k420.y);
            e = clamp(k420.z + mad(k420.w * abs(e), sign(e), e), k420.x, k420.y);
            float x = mad(weights.x, e.x - i.log_exposure, i.log_exposure);
            exposure = exp2(mad(weights.y, e.y - x, x));
        }
        Buffer<float4> film = elements(slot(B, 0x20u));
        float4 f0 = film.Load(0u), f1 = film.Load(1u);
        c = max(0.0f, c * exposure);
        c = saturate((mad(mad(c, f0.x, f1.x), c, f1.y) / mad(mad(c, f0.x, f0.y), c, f1.z) - f1.w) * f0.z);
    }

    float4 k220 = ROW(k, 0x220);
    if (asuint(k220.w) != 0u)
    {
        float4 k210 = ROW(k, 0x210), k230 = ROW(k, 0x230), k240 = ROW(k, 0x240);
        float2 d = uv - k210.xy;
        float2 r = k210.zw * float2(dot(k230.xy, d), dot(k230.zw, d));
        float amount = k220.w * tex1(slot(B, 0xa0u)).Sample(smooth, saturate((dot(r, r) - k240.x) * k240.w)).w;
        bool bright = k240.z > 1.0f;
        float3 to = k220.xyz;
        if (bright) { to = clamp(to, 0.0f, 0.5f); c = c / (k240.z + c); }
        c = mad(to - c, amount, c);
        if (bright) c = k240.z * c / max(1e-6f, 1.0f - c);
    }
    Constants d = constants(word(B, 0x500u));
    if (!tables)
    {
        float s = ROW(d, 0x20).w; float3 t = ROW(d, 0x30).xyz;
        c = select(c < 0.0031308f, s * c, mad(exp2(t.x * log2(c)), t.y, -t.z));
    }

    // Colours leave what is dark, as for the eye at night.
    float4 k450 = ROW(k, 0x450); float2 k460 = ROW(k, 0x460).xy;
    float3 xyz = float3(dot(c, float3(0.5149f, 0.3244f, 0.1607f)), dot(c, float3(0.2654f, 0.6704f, 0.0642f)), dot(c, float3(0.0248f, 0.1248f, 0.8504f)));
    float y = max(0.0f, xyz.y);
    float rods = k450.w * (y * mad(mad(max(0.0f, xyz.z) + y, 1.0f / max(0.01f, xyz.x), 1.0f), 1.33f, -1.68f));
    c = mad(mad(rods, k450.xyz, -c), saturate(mad(0.04f / (0.04f + lum), k460.x, k460.y)), c);

    float4 k480 = ROW(k, 0x480);
    if (asuint(k480.w) != 0u)
    {
        float4 k490 = ROW(k, 0x490);
        float2 t = k480.z * (uv - 0.5f) / float2(mad(k490.z - k490.w, uv.y, k490.w), mad(k490.y - k490.x, uv.x, k490.x)) + (0.5f - k480.xy);
        c = lerp(c, tex2(slot(B, 0x420u)).Sample(smooth, t).xyz, k480.w);
    }

    // The noise that hides the display's steps, and the luminance beside the colour.
    float alpha = luminance(c);
    float3 k180 = ROW(k, 0x180).xyz;
    if (asuint(ROW(d, 0x0).w) == 0u) return saturate(float4(mad(k180, n, c), alpha));
    n = (1.0f - sqrt(1.0f - abs(n))) * sign(n);
    return float4(mad(k180, n, c), alpha);
}
