// fd46520032208bed, compute: the local exposure's grid. Each group counts the brightness of 64 x 64 pixels of the
// graded picture into 32 bins, two neighbouring bins a pixel, and writes one column of the grid.
//
// It computes what the translation computes. The console's code works out the grading anew for each of the 4,096
// pixels; here what holds for the whole group (two texels and the curves' ends) is worked out once, what holds for a
// row once a row, and only the rest for each pixel. Each thread has a histogram of its own, so nothing is added
// atomically, and the sums at the end are taken in the console's order. Against the translation on random inputs: the
// same bits (`precise`: without it the compiler's own order of the sums moves a few pixels to the next bin).

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };   // ud[1].x table A (dword 4), .y table B (dword 5)
ByteAddressBuffer lists : register(t252, space1);           // the tables' lists of view slots
ByteAddressBuffer shifts : register(t253, space1);          // per slot, the raw view's shift
SamplerState smooth : register(s0, space0);

static const uint LAST = 999999u;                           // the heap's null slot
static const uint HEAP = 606783u;                           // the raw view of the title's graphics heap
static const uint END = 2147483584u;
static const float TINY = asfloat(0x322bcc77u);

uint word(uint table, uint at) { return lists.Load(min(((table + at) >> 5u) << 2u, END)); }
Texture2D<float4> tex2(uint at) { Texture2D<float4> r = ResourceDescriptorHeap[min(word(ud[1].y, at), LAST)]; return r; }

groupshared uint bins[64 * 32];
// The bins of a thread's histogram begin one further for each thread: neighbours that count the same brightness
// then touch different banks of the group's memory.
uint place(uint own, uint bin) { return own * 32u + ((bin + own) & 31u); }

struct Curve { precise float3 low, middle, rise, fall; };
Curve curve(float3 low, float3 middle, float3 high, float bend)
{
    Curve c; precise float3 m = mad(bend, mad(low + high, 0.5f, -middle), middle);
    c.low = low; c.middle = m; c.rise = m - low; c.fall = high - m; return c;
}
float3 along(Curve c, float first, float second, float at)
{
    precise float3 from = mad(c.rise, first, c.low), to = mad(c.fall, second, c.middle);
    precise float3 r = mad(to - from, at, from); return r;
}

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex)
{
    uint column = thread & 7u, line_ = thread >> 3u, own = line_ + column * 8u;
    uint i;
    [unroll] for (i = 0u; i < 32u; ++i) bins[own * 32u + i] = 0u;

    uint entry = word(ud[1].y, 128u); bool in_heap = (entry >> 31u) != 0u;
    ByteAddressBuffer constants = ResourceDescriptorHeap[min(in_heap ? HEAP : entry, LAST)];
    uint base = in_heap ? entry << 4u : 0u;
    float4 row[16];
    [unroll] for (i = 0u; i < 16u; ++i) row[i] = asfloat(constants.Load4(min(base + i * 16u, END)));

    entry = word(ud[1].x, 128u); in_heap = (entry >> 31u) != 0u;
    ByteAddressBuffer exposures = ResourceDescriptorHeap[min(in_heap ? HEAP : entry, LAST)];
    precise float exposure = asfloat(exposures.Load(min(in_heap ? entry << 4u : shifts.Load(min(min(entry, 2097151u) << 2u, END)), END)));

    Texture2D<float4> levels = tex2(0u), picture = tex2(32u), other = tex2(64u);
    float2 ends = levels.Load(int3(4, 0, 0)).yz;
    precise float3 a = levels.Load(int3(2, 0, 0)).xyz, b = levels.Load(int3(3, 0, 0)).xyz;

    precise float least = row[14].x;
    Curve down = curve(max(least, mad(row[8].z, a.x, row[5].xyz)), max(least, mad(row[8].w, a.y, row[6].xyz)),
                       max(least, mad(row[9].x, a.z, row[7].xyz)), row[13].z);
    Curve across = curve(max(least, mad(row[12].w, b.x, row[9].yzw)), max(least, mad(row[13].x, b.y, row[10].yzw)),
                         max(least, mad(row[13].y, b.z, row[11].yzw)), row[13].w);

    precise float from = log2(ends.x + TINY), range = max(TINY, log2(ends.y + TINY) - from), per = 1.0f / range;
    bool blended = asuint(row[0].x) != 0u, rounded = asuint(row[2].w) != 0u;
    uint2 size = asuint(row[15].zw), first = group.xy * 64u + uint2(column, line_);

    for (uint y = first.y; y < first.y + 64u && y < size.y; y += 8u)
    {
        precise float fy = 0.5f + float(y), v = row[15].y * fy;
        precise float below = saturate(mad(row[15].y, fy, -row[6].w));
        precise float3 tint = along(down, saturate(row[5].w + saturate(row[8].y * v)), saturate(saturate(row[8].x * below) - row[7].w), v);
        precise float dy = mad(row[15].y, fy, -row[1].y);

        for (uint x = first.x; x < first.x + 64u && x < size.x; x += 8u)
        {
            precise float fx = 0.5f + float(x), u = row[15].x * fx;
            precise float3 c = picture.SampleLevel(smooth, float2(u, v), 0.0f).xyz;
            precise float beyond = saturate(mad(row[15].x, fx, -row[11].x));
            precise float3 tint2 = along(across, saturate(row[10].x + saturate(row[12].z * u)), saturate(saturate(row[12].y * beyond) - row[12].x), u);
            c = c * tint * tint2;

            [branch] if (blended)
            {
                precise float share = 0.0f;
                if (rounded)
                {
                    precise float dx = u - row[1].x;
                    precise float p = row[1].w * mad(row[3].w, dy, row[3].z * dx), q = row[1].z * mad(row[3].y, dy, row[3].x * dx);
                    precise float t = max(0.0f, row[4].w * mad(q, q, mad(p, p, -row[4].x)));
                    precise float inside = 1.0f - exp2(-10.0f * t);
                    precise float outside = asfloat(0x3f7f8034u) + (t > 1.0f ? exp2(10.0f * (t - 2.0f)) : 0.0f);
                    share = row[2].w * (t < 1.0f ? inside : outside);
                }
                share = saturate(mad(saturate(share), row[0].y, row[0].x));
                c = mad(other.SampleLevel(smooth, float2(u, v), 0.0f).xyz - c, share, c);
            }

            c *= exposure;
            precise float light = mad(asfloat(0x3d93a92au), c.z, mad(asfloat(0x3e59999au), c.x, asfloat(0x3f372474u) * c.y));
            light = min(max(ends.x, light), ends.y);
            precise float at = per * (log2(light + TINY) - from), step_ = 31.0f * saturate(at);
            uint bin = min(31u, uint(step_));
            precise float upper = frac(step_), lower = 1.0f - upper; at *= 512.0f;
            uint one = place(own, bin), two = place(own, min(31u, bin + 1u));
            bins[one] += (uint(at * lower) << 16u) | (uint(512.0f * lower) & 0xffffu);
            bins[two] += (uint(at * upper) << 16u) | (uint(512.0f * upper) & 0xffffu);
        }
    }

    GroupMemoryBarrierWithGroupSync();
    if (thread < 32u)
    {
        static const float UNIT = 1.0f / 512.0f;
        precise float back = 1.0f / per, count = 0.0f, sum = 0.0f;
        for (uint r = 0u; r < 8u; ++r)
            [unroll] for (uint k = 0u; k < 8u; ++k)
            {
                uint n = bins[place(r + k * 8u, thread)];
                precise float weight = float(n & 0xffffu) * UNIT;
                count += weight;
                sum = mad(mad(weight * from, per, float(n >> 16u) * UNIT), back, sum);
            }
        RWTexture3D<float4> grid = ResourceDescriptorHeap[min(word(ud[1].y, 96u), LAST)];
        grid[uint3(group.xy, thread)] = float4(sum, count, sum, sum);
    }
}
