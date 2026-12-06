use super::*;

#[test]
fn materials_interpolate_and_pixel_textures_keep_hard_edges() {
	for (sampling, filter) in [
		(Sampling::Material, vk::Filter::LINEAR),
		(Sampling::Pixel, vk::Filter::NEAREST),
	] {
		let sampler = sampling.sampler(1);
		assert_eq!(sampler.mag_filter, filter);
		assert_eq!(sampler.min_filter, filter);
		assert_eq!(sampler.address_mode_u, vk::SamplerAddressMode::REPEAT);
		assert_eq!(sampler.address_mode_v, vk::SamplerAddressMode::REPEAT);
		assert_eq!((sampler.min_lod, sampler.max_lod), (0.0, 0.0));
	}
}

#[test]
fn pbr_sampler_filters_between_consecutive_mip_levels() {
	let sampler = Sampling::Trilinear.sampler(4);
	assert_eq!(sampler.min_filter, vk::Filter::LINEAR);
	assert_eq!(sampler.mag_filter, vk::Filter::LINEAR);
	assert_eq!(sampler.mipmap_mode, vk::SamplerMipmapMode::LINEAR);
	assert_eq!((sampler.min_lod, sampler.max_lod), (0.0, 3.0));
	assert_eq!(Sampling::Trilinear.sampler(1).max_lod, 0.0);
}
