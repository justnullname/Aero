#define WUFFS_CONFIG__MODULES
#define WUFFS_CONFIG__MODULE__BASE
#define WUFFS_CONFIG__MODULE__PNG
#define WUFFS_CONFIG__MODULE__DEFLATE
#define WUFFS_CONFIG__MODULE__ZLIB
#define WUFFS_CONFIG__MODULE__CRC32
#define WUFFS_CONFIG__MODULE__ADLER32

#define WUFFS_CONFIG__STATIC_FUNCTIONS
#define WUFFS_CONFIG__DST_PIXEL_FORMAT__ENABLE_ALLOWLIST
#define WUFFS_CONFIG__DST_PIXEL_FORMAT__ALLOW_BGRA_PREMUL
#define WUFFS_IMPLEMENTATION

#include "wuffs-v0.4.c"
#include "ImageDecoder.h"
#include <fstream>
#include <algorithm>

bool DecodeImageFast(const std::string& filepath, DecodedImage& outImage) {
    std::ifstream file(filepath, std::ios::binary | std::ios::ate);
    if (!file) {
        fprintf(stderr, "[Wuffs] Failed to open file: %s\n", filepath.c_str());
        return false;
    }
    size_t fileSize = file.tellg();
    file.seekg(0, std::ios::beg);
    std::vector<uint8_t> buffer(fileSize);
    if (!file.read(reinterpret_cast<char*>(buffer.data()), fileSize)) {
        fprintf(stderr, "[Wuffs] Failed to read file data: %s\n", filepath.c_str());
        return false;
    }

    wuffs_png__decoder dec;
    wuffs_base__status status = wuffs_png__decoder__initialize(&dec, sizeof(dec), WUFFS_VERSION, WUFFS_INITIALIZE__LEAVE_INTERNAL_BUFFERS_UNINITIALIZED);
    if (!wuffs_base__status__is_ok(&status)) {
        fprintf(stderr, "[Wuffs] Decoder init failed: %s\n", wuffs_base__status__message(&status));
        return false;
    }

    wuffs_base__io_buffer src = {};
    src.data.ptr = buffer.data();
    src.data.len = buffer.size();
    src.meta.wi = buffer.size();
    src.meta.ri = 0;
    src.meta.closed = true;

    wuffs_base__image_config ic = {};
    status = wuffs_png__decoder__decode_image_config(&dec, &ic, &src);
    if (!wuffs_base__status__is_ok(&status)) {
        fprintf(stderr, "[Wuffs] decode_image_config failed: %s\n", wuffs_base__status__message(&status));
        return false;
    }

    outImage.width = wuffs_base__pixel_config__width(&ic.pixcfg);
    outImage.height = wuffs_base__pixel_config__height(&ic.pixcfg);
    wuffs_base__pixel_config__set(&ic.pixcfg, WUFFS_BASE__PIXEL_FORMAT__BGRA_PREMUL, WUFFS_BASE__PIXEL_SUBSAMPLING__NONE, outImage.width, outImage.height);

    size_t pixelSize = outImage.width * outImage.height * 4;
    outImage.pixels.resize(pixelSize);

    wuffs_base__pixel_buffer pb;
    status = wuffs_base__pixel_buffer__set_from_slice(&pb, &ic.pixcfg, wuffs_base__make_slice_u8(outImage.pixels.data(), pixelSize));
    if (!wuffs_base__status__is_ok(&status)) {
        fprintf(stderr, "[Wuffs] pixel_buffer_set failed: %s\n", wuffs_base__status__message(&status));
        return false;
    }

    uint64_t workbuf_len = wuffs_png__decoder__workbuf_len(&dec).max_incl;
    std::vector<uint8_t> workbuf(workbuf_len);

    status = wuffs_png__decoder__decode_frame(&dec, &pb, &src, WUFFS_BASE__PIXEL_BLEND__SRC, wuffs_base__make_slice_u8(workbuf.data(), workbuf.size()), nullptr);
    if (!wuffs_base__status__is_ok(&status)) {
        fprintf(stderr, "[Wuffs] decode_frame failed: %s\n", wuffs_base__status__message(&status));
        return false;
    }

    fprintf(stderr, "[Wuffs] Successfully decoded %dx%d image.\n", outImage.width, outImage.height);
    return true;
}
