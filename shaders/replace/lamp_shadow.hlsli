// lamp_shadow.hlsli: the byte of the lamps' ray-traced shadow atlas, for the programs that write it and read it back:
// the traces 002e93a6cc2aa355, 07c93bfb77fecebb, 0e64f14fae060d04, 96ccb14ef981fd85, dbdbf36298727135 and the
// denoisers b1eb5db361c10621, c07823591d4c66c0. The path runs with `rt_local_shadows` above low.
//
// A departure from the title's code. There the byte is min(class, 3) << 6 | round(63 sqrt(v)): v the share of the
// lamp's light that arrives, class the frames of history behind it, 0 where the history is not to be used. But its
// tiled lighting (TL_PS_*, e.g. 1cd9bc634417a981) reads the atlas as a plain share, byte / 255: a pixel at rest in
// full shadow (class 3, 0xC0) gets three quarters of the light, in every tile that has a block in the atlas, and the
// tiles beside it that have none stay dark. Those are the squares of 8 x 8 drawn pixels seen above low.
//
// Here the byte is the share itself, as near as its class allows: the class is its remainder by 4, and the byte is
// the nearest whole number with that remainder, so less than 4 from 255 v, and what is read back is what was shown.
// The remainder for a class is not the same in the two halves, so that the most common class, 3, has both ends:
// class below 128 is (remainder + 3) & 3, from 128 up the remainder. 0 is no light and 255 all of it.
//
// A share under half a step of 1/255 is stored as 0 whatever its class: a tile that is dark all over has no block and
// is exactly 0, and the smallest light in a block would show its square. 0 reads back as class 3, with one exception:
// class 0 has to be kept (the title gives it to whole tiles where something moved, and a dark pixel that held on to
// its history there would leave a trail). One pixel in each 4 x 4 of the atlas, the first, keeps it as the byte 1,
// and the dark pixels of its 4 x 4 take their class from it.
//
// Rounding leans towards the nearer end (a quarter of a step): with the plain nearest a pixel that gains a quarter of
// the way to black each frame stops at 4/255, and never gets there.
//
// Where a tile takes 4 pixels of the atlas in x, not 8, the lighting reads two shares of 4 bits in the byte. Both are
// the pixel's here, and the class is not kept.
//
// The title's two programs without rays that write the atlas (e6ac855a4cddb16d, eb9a057a81d18c42) store round(255 v):
// crates/yotikz-shader/src/emit/by_hash/code.rs. Their class is then whatever the value's remainder says.

// share: 0 to 1. cls: 0 to 3. at: the pixel in the atlas. width: a tile's width there.
uint lamp_shadow_byte(float share, uint cls, uint2 at, uint width)
{
    float level = 255.0f * saturate(share);
    if (width == 4u)
    {
        return 17u * uint(mad(level, 1.0f / 17.0f, 0.5f));
    }
    if (level < 0.5f)
    {
        return ((cls == 0u) && all((at & 3u) == 0u)) ? 1u : 0u;
    }
    bool upper = level >= 128.0f;
    int rest = int(upper ? cls : ((cls + 1u) & 3u));
    int byte = 4 * int(floor(mad(level - float(rest), 0.25f, upper ? 0.76f : 0.24f))) + rest;
    int first = upper ? 128 : 0;
    byte += (byte < first) ? 4 : 0;
    byte -= (byte > (first + 127)) ? 4 : 0;
    return uint(byte);
}

// The class of a byte read at `at`.
uint lamp_shadow_class(uint byte, Texture2D<float4> atlas, uint2 at, uint width)
{
    if (width == 4u)
    {
        return 3u;
    }
    if (byte == 0u)
    {
        byte = asuint(atlas.Load(int3(at & ~3u, 0)).x) & 255u;
        if (byte == 0u)
        {
            return 3u;
        }
    }
    return ((byte < 128u) ? (byte + 3u) : byte) & 3u;
}

// The square root of the share a byte holds, which is what the title's programs go on with.
float lamp_shadow_root(uint byte)
{
    return (byte < 2u) ? 0.0f : sqrt(float(byte & 255u) * (1.0f / 255.0f));
}
