use strands::types::{ContentBlock, ImageBlock, ToolResultContent, UnknownBlock};

pub struct Replacement {
    in_message: ContentBlock,
    in_tool_result: ToolResultContent,
}

impl Replacement {
    pub fn text(text: &str) -> Self {
        Self {
            in_message: ContentBlock::text(text),
            in_tool_result: ToolResultContent::text(text),
        }
    }

    pub fn unknown(block: UnknownBlock) -> Self {
        Self {
            in_message: ContentBlock::Unknown(block.clone()),
            in_tool_result: ToolResultContent::Unknown(block),
        }
    }
}

pub fn replace_in_message(
    content: &mut [ContentBlock],
    replacement: &mut impl FnMut(&ImageBlock) -> Option<Replacement>,
) {
    for block in content.iter_mut().rev() {
        match block {
            ContentBlock::ToolResult(result) => {
                replace_in_result(&mut result.content, replacement);
            }
            ContentBlock::Image(image) => {
                if let Some(replacement) = replacement(image) {
                    *block = replacement.in_message;
                }
            }
            _ => {}
        }
    }
}

pub fn replace_in_result(
    content: &mut [ToolResultContent],
    replacement: &mut impl FnMut(&ImageBlock) -> Option<Replacement>,
) {
    for part in content.iter_mut().rev() {
        if let ToolResultContent::Image(image) = part
            && let Some(replacement) = replacement(image)
        {
            *part = replacement.in_tool_result;
        }
    }
}
