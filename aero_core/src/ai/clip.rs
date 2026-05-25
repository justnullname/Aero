use std::path::Path;
use ndarray::{Array, Array4};
use ort::session::{Session, builder::GraphOptimizationLevel};
use tokenizers::Tokenizer;
use image::{DynamicImage, imageops::FilterType};

pub struct ClipModels {
    vision_session: Session,
    text_session: Session,
    tokenizer: Tokenizer,
}

impl ClipModels {
    pub fn new<P: AsRef<Path>>(models_dir: P) -> ort::Result<Self> {
        let models_dir = models_dir.as_ref();
        
        let vision_path = models_dir.join("vision_model_quantized.onnx");
        let text_path = models_dir.join("text_model_quantized.onnx");
        let tokenizer_path = models_dir.join("tokenizer.json");

        let vision_session = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .commit_from_file(vision_path)?;

        let text_session = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .commit_from_file(text_path)?;

        let tokenizer = Tokenizer::from_file(tokenizer_path)
            .map_err(|e| ort::Error::new(e.to_string()))?;

        Ok(Self {
            vision_session,
            text_session,
            tokenizer,
        })
    }

    pub fn encode_image(&mut self, img: &DynamicImage) -> ort::Result<Vec<f32>> {
        // CLIP expected size is 224x224
        let resized = img.resize_exact(224, 224, FilterType::Triangle).to_rgb8();
        
        // Normalize
        let mean = [0.48145466, 0.4578275, 0.40821073];
        let std = [0.26862954, 0.26130258, 0.27577711];
        
        let mut tensor = Array4::<f32>::zeros((1, 3, 224, 224));
        for (x, y, pixel) in resized.enumerate_pixels() {
            for c in 0..3 {
                let val = (pixel[c] as f32 / 255.0 - mean[c]) / std[c];
                tensor[[0, c, y as usize, x as usize]] = val;
            }
        }

        let tensor_val = ort::value::Tensor::from_array(tensor)?;
        let inputs = ort::inputs![ "pixel_values" => tensor_val.view() ];
        let outputs = self.vision_session.run(inputs)?;
        
        // Output name might be "image_embeds" or "pooler_output" depending on the ONNX export
        let embed_tensor = outputs["image_embeds"].try_extract_tensor::<f32>()?;
        let embed_slice = embed_tensor.1;
        
        // L2 Normalize the embedding
        let norm: f32 = embed_slice.iter().map(|v| v * v).sum::<f32>().sqrt();
        let normalized = embed_slice.iter().map(|v| v / norm).collect();
        
        Ok(normalized)
    }

    pub fn encode_text(&mut self, text: &str) -> ort::Result<Vec<f32>> {
        let encoding = self.tokenizer.encode(text, true).map_err(|e| ort::Error::new(e.to_string()))?;
        let input_ids = encoding.get_ids().iter().map(|&x| x as i64).collect::<Vec<_>>();
        let attention_mask = encoding.get_attention_mask().iter().map(|&x| x as i64).collect::<Vec<_>>();
        
        let seq_len = input_ids.len();
        
        let input_ids_tensor = ndarray::Array2::from_shape_vec((1, seq_len), input_ids)
            .map_err(|e| ort::Error::new(e.to_string()))?;

        let input_ids_val = ort::value::Tensor::from_array(input_ids_tensor)?;
        
        let inputs = ort::inputs![ 
            "input_ids" => input_ids_val.view()
        ];
        let outputs = self.text_session.run(inputs)?;
        
        let embed_tensor = outputs["text_embeds"].try_extract_tensor::<f32>()?;
        let embed_slice = embed_tensor.1;
        
        // L2 Normalize
        let norm: f32 = embed_slice.iter().map(|v| v * v).sum::<f32>().sqrt();
        let normalized = embed_slice.iter().map(|v| v / norm).collect();
        
        Ok(normalized)
    }
}
