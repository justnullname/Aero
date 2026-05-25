#pragma once
#include <vector>
#include <cstdint>
#include <string>

struct DecodedImage {
    uint32_t width = 0;
    uint32_t height = 0;
    std::vector<uint8_t> pixels; // BGRA 8-bit premultiplied
};

// Returns true if successful. pixels will be filled with BGRA data.
bool DecodeImageFast(const std::string& filepath, DecodedImage& outImage);
