use strands::hooks::{BeforeModelCallEvent, Hook};
use strands::types::{ContentBlock, ToolResultContent};
use strands::{Agent, BoxError};

const DROPPED: &str = "An older image was here, and was dropped.";

pub struct KeepNewestImages {
    most: usize,
}

impl KeepNewestImages {
    pub fn new(most: usize) -> Self {
        Self { most }
    }

    pub fn register(self, agent: &Agent) {
        agent.add_hook_impl::<BeforeModelCallEvent<'_>>(self);
    }
}

#[strands::async_trait]
impl<'a> Hook<BeforeModelCallEvent<'a>> for KeepNewestImages {
    async fn handle(&self, event: &mut BeforeModelCallEvent<'a>) -> Result<(), BoxError> {
        let messages = event.agent_mut().messages_mut().iter_mut().rev();
        messages
            .flat_map(|message| message.content.iter_mut().rev())
            .flat_map(images_of)
            .skip(self.most)
            .for_each(ImagePlace::drop_it);
        Ok(())
    }
}

enum ImagePlace<'a> {
    InMessage(&'a mut ContentBlock),
    InToolResult(&'a mut ToolResultContent),
}

impl ImagePlace<'_> {
    fn drop_it(self) {
        match self {
            Self::InMessage(block) => *block = ContentBlock::text(DROPPED),
            Self::InToolResult(content) => *content = ToolResultContent::text(DROPPED),
        }
    }
}

fn images_of(block: &mut ContentBlock) -> Vec<ImagePlace<'_>> {
    match block {
        ContentBlock::Image(_) => vec![ImagePlace::InMessage(block)],
        ContentBlock::ToolResult(result) => result
            .content
            .iter_mut()
            .rev()
            .filter(|content| matches!(content, ToolResultContent::Image(_)))
            .map(ImagePlace::InToolResult)
            .collect(),
        _ => Vec::new(),
    }
}
